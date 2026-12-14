# Brulion on Google Play

What Google Play needs from the repository, and the owner's work in Play Console as a checklist.
**Brulion is not in the store yet**, and the build is not ready for the first upload either: see
[What the build does not do yet](#what-the-build-does-not-do-yet). Facts about Play Console were
checked against Google's help pages in November 2026; Play Console changes often, so a step marked
**(check in Play Console)** is one where the exact wording, place or rule may differ — trust the
Console over this page there. What this page says about the build was checked against the
repository and the packages of release v0.48.0 in December 2026.

## The app for Google Play

Google Play keeps some permissions for other kinds of apps: "All files access"
(`MANAGE_EXTERNAL_STORAGE`, file managers and backup apps) and `USE_EXACT_ALARM` (alarm clocks and
calendars). The Android app from GitHub and F-Droid declares both, so Google Play gets **an app of
its own**: the same pure-Rust backend, Tauri v2 shell and `brulion-android` Kotlin plugin
([docs/ANDROID.md](ANDROID.md)), built by `scripts/tauri-android-build.sh` with
`BRULION_ANDROID_PLAY=1` ([docs/ANDROID.md](ANDROID.md#a-note-on-distribution)):

| | GitHub, F-Droid | Google Play |
|---|---|---|
| Package | `io.github.januszbit.brulion` | `io.github.januszbit.brulion.play` — `BRULION_ANDROID_ID_SUFFIX=.play`; `BRULION_ANDROID_PLAY=1` alone leaves the package as it is |
| Manifest | the plugin's `AndroidManifest.xml` | the same with `android/play/AndroidManifest.xml` merged over it: no `MANAGE_EXTERNAL_STORAGE`, `READ_EXTERNAL_STORAGE`, `WRITE_EXTERNAL_STORAGE`, `USE_EXACT_ALARM`, no `requestLegacyExternalStorage` |
| Notebook folder | any folder on the shared storage ("All files access") or the app's storage | a folder picked in Android's folder dialog (Storage Access Framework, a persisted permission, no storage permission), kept in two-way sync with the notebook in the app's own storage, on the device ([docs/ANDROID.md](ANDROID.md#a-folder-picked-in-the-systems-dialog)); or the app's storage |
| Exact alarms | `USE_EXACT_ALARM` (Android 13+), `SCHEDULE_EXACT_ALARM` (up to Android 12L) | `SCHEDULE_EXACT_ALARM` on every version: the user turns on "Alarms & reminders" |
| Package format | an APK per ABI (`arm64-v8a`, `armeabi-v7a`) | one bundle (`.aab`) with four ABIs |
| Signed by | the release key (`scripts/android-new-keystore.sh`) | Google (Play App Signing); uploads with the upload key |

The two are separate apps: they install side by side, have their own data, and one never updates
the other. The app itself tells them apart by its permissions — a build that does not ask for
`MANAGE_EXTERNAL_STORAGE` is the Play build (`isPlayBuild` in `BrulionAndroidPlugin.kt`) — and
*Settings → Android → Permissions & storage* then offers the picked folder instead of "All files
access". Everything else — reminders, widgets, "Share → Brulion", the AI chat and its "Report
response" action, sync with Nextcloud, Syncthing through the picked folder, GitHub — is the same
code.

## What the build does not do yet

Found while this page was checked against the code. Each is a gap between what the page asks for
and what the repository does today; close them (or decide otherwise) before the first upload, for
the package name of the first upload is final.

1. **The package name.** `BRULION_ANDROID_PLAY=1` — and the `play` input of
   `.github/workflows/tauri-android.yml`, which sets it — changes the manifest and the signing
   key, not the package: the bundle is still `io.github.januszbit.brulion`. The suffix comes from
   `BRULION_ANDROID_ID_SUFFIX=.play` with `BRULION_ANDROID_LABEL=Brulion` (without the label the
   launcher says "Brulion Dev"), which only a local build can set; the workflow has no input for
   it. The script adds the suffix to the generated Gradle project once and never takes it out or
   changes it, so build in a checkout whose `src-tauri/gen/android` has no other suffix (the
   folder is generated; removing it is safe). No build with both has been run for this page:
   read the package from the bundle before uploading (section 4).
2. **The new-version check.** The Play build asks GitHub for a newer release like the GitHub build
   (`app_check_update` in `src-tauri/src/platform_desktop.rs`; *Settings → Application → Check for
   updates automatically*). Google Play updates the app itself, and the privacy policy says the
   Play app does not check; the build has no switch for it yet (`BRULION_UPDATE_CHECK`, which the
   store recipes set, is not read).
3. **The privacy policy against the code.** `docs/PRIVACY.md` (section 6) still lists a microphone
   permission, models that run on the phone and a backup that leaves secrets out; the Android
   build declares no microphone permission, runs no model on the device, and its manifest says
   nothing about backups (section 7). The app's *Settings → Security → Privacy policy → Read →
   Full policy* opens `https://github.com/janusz-bit/brulion/blob/main/PRIVACY.md`, where there is
   no file. Bring both in line before giving Play Console the policy's address.
4. **The address of an AI report.** "Send via Email" of "Report response" writes to
   `security@brulion.app`, fixed in `src-tauri/src/ai.rs`; nothing sets another address. Play's
   policy for AI apps wants reports to arrive somewhere (section 7): make sure that address is the
   developer's, or change it.
5. **The bundle of a GitHub release is not this app.** `.github/workflows/tauri-release.yml` builds
   `brulion-<version>-tauri.aab` without `play`: the GitHub app as a bundle, with "All files
   access", signed with the release key. Never upload it to Google Play.

## Checklist

1. [Developer account](#1-developer-account): register, verify your identity; a new personal
   account must run a closed test with at least 12 testers for 14 days before production.
2. [Create the app](#2-create-the-app) in Play Console.
3. [Upload key](#3-play-app-signing-and-the-upload-key): `scripts/android-new-keystore.sh --play`;
   Play App Signing keeps the app signing key.
4. [Build and sign the AAB](#4-building-and-signing-the-aab): `scripts/tauri-android-build.sh` with
   `BRULION_ANDROID_PLAY=1`, `BRULION_ANDROID_AAB=1` and the `.play` suffix.
5. [Store listing](#5-store-listing) from `fastlane/metadata/android/` in English, Polish and
   German (with the Play variant of the description's last paragraph) and the feature graphic.
6. [Privacy policy](#6-privacy-policy): <https://janusz-bit.github.io/brulion/privacy.html>.
7. [App content](#7-app-content): Data safety, permissions (foreground service with a video,
   full-screen intent), ads, app access, content rating, target audience, AI-generated content,
   other declarations.
8. [Release tracks](#8-release-tracks): the first AAB by hand to internal testing, then closed
   testing (12 testers, 14 days), apply for production access.
9. [Releases from CI](#9-releases-from-ci): secrets for the upload key; the Android workflow
   builds the bundle, nobody but you uploads it.
10. [Apps outside Google Play](#10-apps-outside-google-play-developer-verification): register the
    GitHub/F-Droid app (`io.github.januszbit.brulion` and the release key) for Android's developer
    verification.

## 1. Developer account

* **Personal or organisation.** <https://play.google.com/console/signup>; a one-time fee (US$25)
  either way. An **organisation** account needs a D-U-N-S number (free from Dun & Bradstreet,
  takes days to weeks) and the organisation's details; a **personal** account needs your legal
  name, address and an identity document. Both verify the contact e-mail and phone number. For a
  project of one person a personal account is enough.
* **Identity verification** is required for every account; until it is done you cannot publish
  (check in Play Console for the documents asked in your country).
* **Testing before production (personal accounts created after 13 November 2023):** production
  (and pre-registration) stays locked until you have run a **closed test with at least 12 testers
  who stayed opted in for 14 days in a row**, then applied for production access on the Console's
  Dashboard (answers about the test, the app and its readiness; Google's review "usually takes
  seven days or less"). A tester who leaves and comes back starts the 14 days again; too few
  testers or too little engagement may mean more testing. Organisation accounts are exempt. Plan
  the testers early (a Google Group or an e-mail list of 15–20 people, so dropouts do not reset the
  clock).
* **What the store shows about you:** the developer name, the contact e-mail (and website); for a
  personal account without paid apps or in-app purchases the address is not shown publicly (check
  in Play Console).
* The verified Play account also counts for Android's developer verification of apps outside Play
  (section 10).

## 2. Create the app

Play Console → **Create app**:

* App name **Brulion** (at most 30 characters), default language **English (United States) –
  en-US**, **App**, **Free** (a free app can never become paid), accept the declarations.
* The package name is set by the **first upload** and can never change or be used again:
  `io.github.januszbit.brulion.play`. Upload an AAB of the Play build only (section 4), and read
  its package first — the bundle of a GitHub release and a Play build without the suffix both say
  `io.github.januszbit.brulion`.
* Store settings: category **Productivity**, contact e-mail (required, public), website
  `https://janusz-bit.github.io/brulion/`.
* Translations of the listing: add **Polish – pl-PL** and **German – de-DE** (section 5).

## 3. Play App Signing and the upload key

New apps on Google Play use **Play App Signing**: Google keeps the **app signing key** that signs
what users install, and you sign every upload with an **upload key** that Google checks. Keep the
default, a key generated by Google: the Play app is a package of its own, so there is no reason to
give Google the release key of the GitHub/F-Droid app.

* **Make a separate upload key** (outside the repository, like the release key):

  ```sh
  scripts/android-new-keystore.sh --play   # ~/.local/share/brulion/brulion-play-upload.jks, alias brulion-upload
  ```

  It prints the certificate's SHA-256, the `gh secret set` commands for the
  `PLAY_UPLOAD_KEYSTORE_*` secrets (section 9), the command that runs the Android workflow with
  `play`, and the local build command. The password is ASCII only (keytool's PKCS12 takes no
  other characters). By hand it is
  `keytool -genkeypair -keystore brulion-play-upload.jks -storetype PKCS12 -alias brulion-upload
  -keyalg RSA -keysize 4096 -validity 10000 -dname "CN=Brulion upload key, O=Brulion"`.
  Back it up with its password (a password manager).
* **The first upload decides the upload key**: whatever key signs the first AAB becomes the upload
  key. Never upload an AAB signed with the throwaway key: `scripts/tauri-android-build.sh` makes
  one when it is given no keystore and says so (a warning, `signing=throwaway` in the workflow's
  outputs and summary). The upload key can also be the release key — without
  `PLAY_UPLOAD_KEYSTORE_*` the build takes `ANDROID_KEYSTORE_*`, then `QT_ANDROID_KEYSTORE_*`
  ([docs/RELEASE_TAURI.md](RELEASE_TAURI.md#android-signing-secrets-precedence)) — but a separate
  key keeps the release key out of Play's reach and is replaceable.
* **A lost or leaked upload key** is replaceable: Play Console → Test and release → App integrity →
  Play app signing → **Request upload key reset** (check in Play Console), with the certificate of
  a new key:

  ```sh
  keytool -export -rfc -keystore NEW.jks -alias brulion-upload -file upload_certificate.pem
  ```

  Google resets it after a short wait (days); until then nothing can be uploaded. The app signing
  key cannot be lost: Google keeps it.
* The app's certificates (SHA-1/SHA-256 of the app signing key and of the upload key) are on the
  same Console page.

## 4. Building and signing the AAB

The app for Google Play is a universal 4-ABI AAB (Play takes bundles only) of the package
`io.github.januszbit.brulion.play`. Android `versionCode` follows the per-ABI formula
`(major·1000000 + minor·1000 + patch)·10 + abi_digit` (`scripts/tauri-android-helpers.py`,
`scripts/tauri-android-build.sh`), where `abi_digit` is `0` for the universal `.aab` (and multi-ABI
`-tauri.apk`), `1` for `armeabi-v7a`, `2` for `arm64-v8a`, `3` for `x86`, and `4` for `x86_64`
(e.g., `480010` for the `0.48.1` `.aab`, `480011`–`480014` for per-ABI APKs; releases up to `0.48.0`
used the shared `major·1000000 + minor·1000 + patch` code `48000`, so `0.48.1` upgrades every
earlier install). `minor` and `patch` stay below `1000` and `major` below `210` (Android/Play
ceiling `2_100_000_000`). Play refuses a `versionCode` it was ever given, even for a release that
was deleted, so a rebuilt version goes out as a new patch version.

* **Script** (an x86_64 host with the Android SDK and NDK, the Rust Android targets, Node.js and a
  JDK, [docs/ANDROID.md](ANDROID.md#prerequisites)):

  ```sh
  read -r -s -p 'Upload key password: ' PLAY_UPLOAD_KEYSTORE_STORE_PASS; echo; export PLAY_UPLOAD_KEYSTORE_STORE_PASS
  BRULION_ANDROID_PLAY=1 BRULION_ANDROID_AAB=1 \
    BRULION_ANDROID_ID_SUFFIX=.play BRULION_ANDROID_LABEL=Brulion \
    PLAY_UPLOAD_KEYSTORE_PATH=~/.local/share/brulion/brulion-play-upload.jks \
    PLAY_UPLOAD_KEYSTORE_ALIAS=brulion-upload \
    bash scripts/tauri-android-build.sh
  # dist-android-tauri/brulion-<version>-tauri.aab (Play Console) and per-ABI APKs
  ```

  `BRULION_ANDROID_PLAY=1` copies `android/play/AndroidManifest.xml` into the generated project's
  release source set (it removes "All files access", the legacy storage permissions and
  `USE_EXACT_ALARM`, and keeps `SCHEDULE_EXACT_ALARM` on all Android versions) and makes the
  build prefer `PLAY_UPLOAD_KEYSTORE_*`. `BRULION_ANDROID_ID_SUFFIX` adds the application id
  suffix and merges `android/beside/AndroidManifest.xml`, the launcher label of
  `BRULION_ANDROID_LABEL` ("What the build does not do yet", 1). The script verifies each
  package's signature, ABIs, `versionCode`, the compression of its `.so` files and that no library
  carries WebView debugging (`scripts/tauri-android-helpers.py`); it does **not** check the
  package name or that the permissions are gone.
* **Read the bundle before uploading** — the package, the `versionCode` and the permissions:

  ```sh
  nix shell nixpkgs#bundletool -c bundletool dump manifest \
    --bundle=dist-android-tauri/brulion-<version>-tauri.aab |
    grep -E 'package=|versionCode=|uses-permission'
  ```

  It must say `package="io.github.januszbit.brulion.play"` and name neither
  `MANAGE_EXTERNAL_STORAGE`, `READ_EXTERNAL_STORAGE`, `WRITE_EXTERNAL_STORAGE` nor
  `USE_EXACT_ALARM`.
* **The build always signs** what it makes. `nix run .#brulion-android-sign` signs an APK or a
  bundle that came unsigned from elsewhere, on the machine that keeps the key
  ([docs/ANDROID.md](ANDROID.md#signing)).
* **CI**: Actions → **Tauri Android Package** (`.github/workflows/tauri-android.yml`) → Run
  workflow with **`play`** and **`universal`** (section 9): `BRULION_ANDROID_PLAY=1` and
  `BRULION_ANDROID_AAB=1`, the `PLAY_UPLOAD_KEYSTORE_*` secrets first — and, today, the package
  without the suffix.
* **ABIs**: the `.aab` has all four ABIs (`arm64-v8a`, `armeabi-v7a`, `x86`, `x86_64`) unless
  `BRULION_ANDROID_TARGETS` narrows them (Play delivers each device its own split).
* **Play's technical requirements**: 16 KB ELF page alignment on 64-bit `.so` libraries
  (`-Wl,-z,max-page-size=16384`, Android 15+), uncompressed page-aligned `.so` inside the `.aab`,
  and a recent target API — the manifest of the bundle says which (`targetSdkVersion`; check in
  Play Console for the one required this year).

## 5. Store listing

The texts and pictures are in `fastlane/metadata/android/<locale>/` — `en-US`, `pl` and `de`;
F-Droid reads the same files. `scripts/check-fastlane-metadata.sh` checks them against both
stores' limits, the stricter where they differ, and `.github/workflows/fastlane-metadata.yml` runs
it with its tests (`tests/scripts/tst_check_fastlane_metadata.sh`).

| Play Console field | File under `fastlane/metadata/android/<locale>/` | Limit |
|---|---|---|
| App name | `title.txt` | 30 characters |
| Short description | `short_description.txt` | 80 characters |
| Full description | `full_description.txt` (see below) | 4000 characters |
| App icon | `images/icon.png` (`en-US` only) | 512 × 512 PNG, 32-bit with alpha, at most 1 MB |
| Feature graphic | `images/featureGraphic.png` | 1024 × 500, PNG or JPEG, no alpha |
| Phone screenshots | `images/phoneScreenshots/*.png` | 2–8, sides 320–3840 px, the long side at most 2.3 × the short one, no alpha |
| Release notes ("What's new") | `changelogs/<versionCode>.txt` | 500 characters |

* **Languages.** Play Console's languages and the folders that hold their texts:

  | Play Console | Folder | Texts | Pictures |
  |---|---|---|---|
  | English (United States) – **en-US**, the default | `fastlane/metadata/android/en-US/` | title, descriptions, changelogs | icon, feature graphic, three screenshots |
  | Polish – **pl-PL** | `fastlane/metadata/android/pl/` | title, descriptions, changelogs | feature graphic, three screenshots |
  | German – **de-DE** | `fastlane/metadata/android/de/` | title, descriptions, changelogs | none in the repository |

  Fastlane's folder names (`pl`, `de`) are not Play's codes (`pl-PL`, `de-DE`): pick the language
  in Play Console by its name and paste from the folder. A translation without its own pictures
  shows the default language's (check in Play Console): for **de-DE** that is the English
  screenshots and feature graphic, unless you upload German ones —
  `scripts/play-feature-graphic.sh -l de` writes the German feature graphic ("Markdown-Notizen,
  die offline funktionieren") as `images/featureGraphic.png` of the `de` folder; German
  screenshots would have to be taken.
* **The full description's last paragraph is about the GitHub/F-Droid app** ("All files access").
  In Play Console replace it with:
  * en-US: "Pick the notebook's folder in Android's own folder dialog — for example a folder that
    Syncthing syncs — and Brulion keeps it in sync with its own copy, with no storage permission.
    Or keep the notebook in the app's storage and sync it with Nextcloud."
  * pl-PL: "Folder notatnika wybierasz w systemowym oknie wyboru folderu Androida — np. folder
    synchronizowany przez Syncthing — a Brulion synchronizuje go z własną kopią, bez uprawnień do
    pamięci. Możesz też trzymać notatnik w pamięci aplikacji i synchronizować go z Nextcloudem."
  * de-DE: "Den Ordner des Notizbuchs wählst du im Ordnerdialog von Android — zum Beispiel einen
    Ordner, den Syncthing synchronisiert —, und Brulion hält ihn mit seiner eigenen Kopie synchron,
    ohne Speicherberechtigung. Oder das Notizbuch bleibt im Speicher der App und wird mit
    Nextcloud synchronisiert."
* **Feature graphic**: made by `scripts/play-feature-graphic.sh` from
  `packaging/google-play/feature-graphic.svg` (the logo, "Brulion" and a tagline per language, in
  the repository's own fonts only, librsvg and optipng of the flake's nixpkgs): re-run it after a
  change of the logo or a tagline; the result is the same on every machine.
* **Screenshots**: `docs/images/phone-*.png` copied as `phoneScreenshots`
  ([docs/ANDROID.md](ANDROID.md#f-droid-and-izzyondroid)). They show the GitHub app; make sure
  none shows "All files access" or the new-version message. Play recommends larger screenshots (at
  least 1080 px) for its promoted places (check in Play Console).
* **Release notes**: `scripts/release.sh` writes `changelogs/<versionCode>.txt` for every locale's
  folder at each release, named by the `versionCode` of the universal package — the bundle's own
  (`480010.txt` for 0.48.1).
* **Category** Productivity; **tags** (up to five) e.g. Notes, Productivity, To-do list, Calendar.
* Nothing uploads the listing: it is edited in Play Console.

## 6. Privacy policy

**<https://janusz-bit.github.io/brulion/privacy.html>** — `docs/PRIVACY.md` (English, then the
Polish "Polityka prywatności" at `#polityka-prywatnosci`; there is no German text) rendered by
`scripts/fdroid-repo.sh` with `scripts/markdown-page.py` into the project's GitHub Pages every time
the site is built: with every published release and every push to `main` that changes the policy
(`.github/workflows/fdroid.yml`; by hand: `gh workflow run fdroid.yml`).

* Play Console → App content → **Privacy policy**: that address.
* In the app: *Settings → Security → Privacy policy → Read* shows a summary, and its **Full
  policy** button should open the address above (Play wants the policy reachable inside the app
  too) — today it opens a page that does not exist ("What the build does not do yet", 3).
* Keep it true: a new connection, permission or anything that sends data goes into
  `docs/PRIVACY.md` (both languages, a new date) and into the Data safety form below. Today the
  policy is ahead of the Android build in places (the same item 3).

## 7. App content

Play Console → Policy → **App content** (check in Play Console for the current list). For Brulion:

### Data safety

What the Android build does, read from the code and from the packages of v0.48.0 (December 2026):

* **Nothing goes to the developer.** No analytics, crash reporting, ads, Firebase or Google Play
  services; no account; the developer runs no server. The package's native libraries are
  `libbrulion_lib.so` (the Rust app; its TLS is `rustls`) and the NDK's `libc++_shared.so`,
  nothing else. The event log stays on the device unless the user shares it.
* **What leaves the device, only for features the user turns on, to servers the user chooses**:
  the notebook's files to their Nextcloud/WebDAV server (optionally encrypted on the device before
  upload), CalDAV calendars and calendar subscriptions, a GitHub repository (with their token),
  publishing (Git Pages on GitHub, GitLab or Forgejo, WebDAV, a public Nextcloud link); AI
  requests — messages, parts of the notebook, attached pictures — to the AI provider they chose
  with their own key (Anthropic, or OpenAI and any compatible server); the AI chat of an agent on
  their own computer (`brulion-cli acp serve`, [docs/CLI.md](CLI.md#ai-agents-for-other-devices));
  one-off imports (Microsoft To Do, OneNote, Todoist, Airtable).
* **To GitHub, unless the user turns it off**: the new-version check (GitHub sees the IP
  address; nothing about the user or the notes is sent; "What the build does not do yet", 2).
* **Downloads on request**: pictures linked in notes, when the user allows pictures from the web.
* **On-device only**: Syncthing's local API (`127.0.0.1`), "Share → Brulion", automation
  intents; photos are taken by the camera app (Brulion has no camera permission).
* **Not in the Android build**: a model that runs on the phone (the package has no `llama.cpp` or
  `whisper.cpp`; [docs/ANDROID.md](ANDROID.md#system-integration--helpers)), and a microphone
  permission — voice notes and dictation cannot record without one.
* **Encryption in transit**: the hosts Brulion knows are HTTPS, and the WebView loads no
  cleartext content (`usesCleartextTraffic` is `false` in the merged manifest). The Rust HTTP
  client is not bound by that flag: a user may enter a plain `http://` address for a server of
  their own (the settings suggest one for a local AI server and for Syncthing's API).
* **Secrets** (passwords, keys, tokens) are files in the app's private storage
  (`src-tauri/src/keychain.rs`), never synced with the notebook. The manifest sets neither
  `android:allowBackup` nor backup rules, so Android's defaults decide whether they are in a
  device backup: find out before saying they are not.

**Check on the Play build itself before filling in the form** — the code leaves these open: whether
*Settings → Attachments & speech* offers the download of a model file from Hugging Face on a
phone (then add it to "Downloads on request"), and what a device backup of the app contains.

Google's definition decides the answers: "'Collect' means transmitting data from your app off a
user's device", "irrespective of whether data is transmitted to you or a third-party server";
transfers "based on a specific user-initiated action" are not "sharing". Data that never leaves the
device is not declared. Recommended answers (conservative — they describe what the app can send
at the user's request):

* Does your app collect or share any of the required user data types? **Yes.**
* Is all of the user data collected by your app encrypted in transit? **No** — plain `http://`
  addresses the user enters are allowed. (Answering Yes would need the Play build to refuse
  `http://` for servers other than the device itself.)
* Do you provide a way for users to request that their data is deleted? The developer holds no
  data and the app has no accounts; say so where the form allows (deletion: uninstalling, and on
  the user's own servers). Check in Play Console which answer fits an app without accounts.
* Data types, each **collected: yes, shared: no, processed ephemerally: no, optional** (users can
  choose), purpose **App functionality**:
  * Files and docs — the notebook's files synced, committed, published or sent to an AI provider;
  * Photos — pictures in the notebook, a photo attached to an AI message;
  * Audio → Voice or sound recordings — only if the notebook holds recordings made elsewhere: they
    are files of the notebook, synced with it;
  * App activity → Other user-generated content — the AI chat's messages to the AI provider.
* Not collected: location, personal info (name, e-mail address, …), financial info, health and
  fitness, messages (e-mail, SMS), contacts, calendar (CalDAV events go between the device and the
  user's own server — if you count them, add Calendar → Calendar events the same way), web
  browsing, app info and performance (crash logs, diagnostics), device or other IDs (the device's
  name, which an agent's pairing and the names of conflict copies carry, goes only to the user's
  own computer and server).

A lighter reading — "No data collected", as many local-first apps answer — treats every transfer
as going to the user's own accounts. It does not fit the AI provider, a third party that receives
the user's notes, so this page recommends the declaration above.

### Permissions

The Play build's merged manifest (section 4, "Read the bundle before uploading") has the
permissions of the GitHub build — read from v0.48.0's packages — less the four that
`android/play/AndroidManifest.xml` removes:

| Permission | Declaration in Play Console | Used by |
|---|---|---|
| `FOREGROUND_SERVICE`, `FOREGROUND_SERVICE_DATA_SYNC` | **Foreground service: yes** — description, impact, **video** | `AgentService`: an AI chat's turn or an agent on the user's computer answering while the screen is off |
| `USE_FULL_SCREEN_INTENT` | **Full-screen intent** declaration | the alarm screen over the lock screen (`AlarmActivity`) |
| `SCHEDULE_EXACT_ALARM` | none (only `USE_EXACT_ALARM` needs one; not in the Play build) | reminders and alarms at the exact minute |
| `POST_NOTIFICATIONS`, `RECEIVE_BOOT_COMPLETED`, `VIBRATE`, `WAKE_LOCK`, `USE_BIOMETRIC`, `INTERNET` | none | reminders and the agent's notification, re-arming after a restart, vibration, the agent's wake lock, the app lock, the network |
| `<package>.DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION` | none | androidx's own signature permission for receivers that are not exported |

Not in the manifest: `RECORD_AUDIO`, `CAMERA`, `MODIFY_AUDIO_SETTINGS`, `ACCESS_NETWORK_STATE`,
`FOREGROUND_SERVICE_SPECIAL_USE`, `QUERY_ALL_PACKAGES` (and no `<queries>` element at all),
`READ_MEDIA_*` (no photo and video permissions declaration), location, SMS, call log,
accessibility services, the advertising ID; and in the Play build `MANAGE_EXTERNAL_STORAGE`,
`READ_EXTERNAL_STORAGE`, `WRITE_EXTERNAL_STORAGE`, `USE_EXACT_ALARM`.

* **Foreground service (dataSync).** Play asks a description, what happens to the user if the
  task is deferred and if it is interrupted, a **link to a video** that shows the steps a user
  takes to start it, and a use case. The service runs only when *Settings → Android → Keep agents
  running with the screen off* is on and an AI or agent session is at work
  ([docs/ANDROID.md](ANDROID.md#system-integration--helpers)). Suggested:
  * use case **Network transfer: Upload or download** (the app fetches what the AI provider or the
    agent on the user's computer writes);
  * description: "While an AI provider or an AI agent on the user's own computer answers a
    question the user asked in Brulion's AI chat, the app keeps the connection and fetches the
    answer, so the answer arrives with the screen off. The service runs only during that answer
    and shows a notification with Stop.";
  * deferred: "The answer the user is waiting for does not arrive until the app is opened again";
    interrupted: "The answer stops in the middle; the user has to ask again";
  * video (unlisted on YouTube, about 30 s, on a phone): Settings → Android → Keep agents running
    with the screen off; AI chat → ask; the notification appears; lock the screen; unlock — the
    answer has arrived.

  Google recommends a user-initiated data transfer job instead of a dataSync service for network
  transfers a user starts. If the declaration is refused, the fallback is a Play build without the
  service (the answer arrives only while the app is open).
* **Full-screen intent.** On Android 14+ Play grants `USE_FULL_SCREEN_INTENT` by default only to
  apps whose core functionality is **calling or alarms**. Brulion's alarms (⏰!) ring like an
  alarm clock; declare the alarm functionality and see whether Play accepts it. If not, users turn
  "Full screen notifications" on themselves (Brulion opens the screen) and without it the alarm
  still rings, as an ordinary notification ([docs/ANDROID.md](ANDROID.md#permissions)).
* **Exact alarms.** On Android 14+ `SCHEDULE_EXACT_ALARM` is no longer granted to new installs:
  the user turns "Alarms & reminders" on (*Settings → Android → Permissions & storage* opens the
  screen); without it reminders come a few minutes late.

### Other declarations

* **Ads**: No. **Advertising ID**: the app does not use it (no Google Play services, no
  `com.google.android.gms.permission.AD_ID` in the manifest).
* **App access**: no login of Brulion's own — "All functionality is available without any special
  access". Sync, GitHub and the AI providers use the user's own accounts and keys; say so in the
  instructions field, and that the on-device features (notes, journal, reminders) need nothing
  (check in Play Console whether the reviewers ask for a test account anyway).
* **Content rating** (IARC questionnaire): category "Utility, Productivity, Communication, or
  Other" (check in Play Console); no violence, sexual content, bad language, drugs, gambling;
  users cannot talk to each other in the app; no location sharing; no purchases. If asked about
  generative AI or unmoderated content: the AI chat answers with the user's chosen provider. The
  rating is assigned by IARC from the answers (likely the lowest age groups).
* **Target audience and content**: **18 and over** (or 13+ at the lowest) and "not designed to
  appeal to children" — the AI chat talks to providers the user picks, without Brulion's own
  moderation, and choosing ages under 13 brings in the Families policy.
* **News app**: No. **COVID-19 contact tracing or status**: No. **Government app**: No.
  **Financial features**: None. **Health apps**: none — though Brulion has a gym log and habit
  tracking (the built-in plugins `silownia` and `nawyki`, which record what the user types;
  [docs/WASM-PLUGINS.md](WASM-PLUGINS.md)); if the form asks about fitness tracking, answer for
  those (check in Play Console).
* **AI-generated content** (Play's policy for generative AI apps): apps must let users **report or
  flag offensive AI-generated content without leaving the app**. Brulion's AI chat has "Report
  response" on its answers: an in-app dialog with a reason and a comment, from which the report
  goes as a prefilled public GitHub issue ("Open on GitHub"), by a prefilled e-mail ("Send via
  Email"; its address: "What the build does not do yet", 4) or is copied. Mention it in the
  declaration; sending opens the browser or the e-mail app — if the review objects to that, a
  report would need a server of the developer's.
* **Extensions, plugins and downloaded code.** Play's Device and Network Abuse policy forbids
  downloading executable code (dex, JAR, `.so`) from outside Play, and allows code that runs in an
  interpreter or virtual machine without direct access to Android APIs, as long as it does not
  break Play's policies. Brulion has two such layers, both fed from the user's own notebook and
  both reaching only the `brulion` API, with writing, AI and app access granted by the user
  ([docs/EXTENSIONS.md](EXTENSIONS.md); [docs/WASM-PLUGINS.md](WASM-PLUGINS.md), "Sandbox and
  Limits"): Luau scripts in notes, run by the embedded Luau interpreter, and WebAssembly plugins —
  the four built in and those stored as notes of the notebook's plugin folder — run by `wasmi`,
  an interpreter written in Rust. The app downloads no native code.

## 8. Release tracks

* **Internal testing**: up to 100 testers by e-mail; a release usually reaches them within minutes
  (check in Play Console how much review it gets). Start here: upload the first AAB **by hand** (Test and release → Testing →
  Internal testing → Create new release; the API cannot create an app's first release), fill in the
  release notes from `changelogs/<versionCode>.txt`.
* **Closed testing**: the 12 testers × 14 days of section 1 (a list of e-mails or a Google Group;
  testers opt in through the link Play gives). Promote a release from internal testing.
* **Production**: after production access is granted; a staged rollout (e.g. 20 %) first. Every
  production release goes through review.
* Until the app has been published to any track, Play keeps it a **draft app**, and the API takes
  only draft releases.

## 9. Releases from CI

**CI never publishes anything to Google Play**, and a release does not build the Play app:
`.github/workflows/tauri-release.yml` calls `.github/workflows/tauri-android.yml` with `aab` and
`universal` but without `play`, so the `brulion-<version>-tauri.aab` among a GitHub release's
files is the GitHub app ("What the build does not do yet", 5).

The Play bundle is a run of the Android workflow by hand, on the release's tag:

```sh
gh workflow run tauri-android.yml --ref vX.Y.Z -f play=true -f universal=true
```

* `play` sets `BRULION_ANDROID_PLAY=1` and `BRULION_ANDROID_AAB=1` and hands the build the
  `PLAY_UPLOAD_KEYSTORE_*` secrets; `universal` builds all four ABIs (without it the bundle has
  `arm64-v8a` only).
* The bundle and the APKs are in the workflow artifact **`brulion-tauri-android`** (14 days); the
  run's summary lists the files with their SHA-256 and warns when the key was a throwaway one.
* It has the Play manifest and the upload key, but not yet the `.play` package ("What the build
  does not do yet", 1): until the workflow can set the suffix, the bundle for Play Console is the
  local build of section 4.
* Upload the AAB in Play Console yourself, with the version's release notes
  (`changelogs/<versionCode>.txt` of `en-US`, `pl` and `de`). Play keeps every `versionCode` it
  was given, so upload a version only once the GitHub release it belongs to is published.

Secrets (Settings → Secrets and variables → Actions):

| Name | What | Without it |
|---|---|---|
| `PLAY_UPLOAD_KEYSTORE_BASE64`, `PLAY_UPLOAD_KEYSTORE_STORE_PASS`, `PLAY_UPLOAD_KEYSTORE_KEY_PASS`, `PLAY_UPLOAD_KEYSTORE_ALIAS` | the upload key (`scripts/android-new-keystore.sh --play` prints the commands) | the release key (`ANDROID_KEYSTORE_*`, then `QT_ANDROID_KEYSTORE_*`; [docs/RELEASE_TAURI.md](RELEASE_TAURI.md#android-signing-secrets-precedence)), else a throwaway key that Play must never get as the upload key |

Uploading by hand in Play Console keeps every step there: creating the app, the closed test and the
staged production rollout.

## 10. Apps outside Google Play: developer verification

Google now requires apps installed on certified Android devices to come from a **verified
developer** who registered the app's package name — **also apps installed from outside Google
Play**, like the GitHub/F-Droid app (Android Developers Blog, March and June 2026):

* enforcement started on **30 September 2026** for users in Brazil, Indonesia, Singapore and
  Thailand; Google will extend it **worldwide in 2027** (no date yet);
* a developer whose Play Console account is verified is a verified developer; register the apps
  you distribute outside Play in **Play Console** (or in the Android Developer Console, for
  developers without Play) — here `io.github.januszbit.brulion` with the release key's
  certificate (check in Play Console for what the registration asks);
* unregistered apps can still be installed with `adb` or Android's "advanced flow" for apps of
  unverified developers;
* a "limited distribution" account (no ID, no fee) covers up to 20 devices only — not enough for a
  public app;
* an APK that F-Droid itself builds and signs (f-droid.org, docs/ANDROID.md "Building from source")
  is F-Droid's signature; how f-droid.org deals with verification is F-Droid's question. Brulion's
  own F-Droid repository serves the release key's APKs, covered by the registration above.
