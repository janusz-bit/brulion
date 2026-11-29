// Brulion — offline-first Markdown notes. SPDX-License-Identifier: AGPL-3.0-or-later
#pragma once

// Android only (compiled when CMake's ANDROID is set): the C++ side of
// android/src/io/github/januszbit/brulion/android/BrulionAndroid.kt, see docs/ANDROID.md.

#include <QJsonArray>
#include <QJsonObject>
#include <QList>
#include <QObject>
#include <QRect>
#include <QString>
#include <QStringList>

namespace brulion::platform {

/// Result of AndroidBridge::scheduleReminders().
struct ScheduleResult
{
    bool ok = false;     ///< false: the call failed (`error` says why) and the armed set is unchanged
    int scheduled = 0;   ///< reminders armed now (future ones, at most 400, plus pending snoozes)
    bool exact = false;  ///< exact alarms; false = the inexact fallback (no exact-alarm permission)
    QString error;
};

/// Result of AndroidBridge::saveToDownloads().
struct DownloadResult {
    bool ok = false;
    bool unsupported = false; ///< Android 9: no MediaStore downloads (write the file directly)
    QString name;             ///< the file's name in Downloads ("Notatki (1).zip" when taken)
    QString error;
};

/// A document picked through the system's picker (Storage Access Framework), for imports.
struct DocumentInfo {
    QString uri;  ///< document URI (a picked tree: the URI of its root document)
    QString name; ///< display name
    bool isDir = false;
    qint64 size = -1;       ///< -1 = unknown
    bool isVirtual = false; ///< no bytes of its own (Google Docs in Drive)
};

/// Result of AndroidBridge::documentInfo() / listDocuments().
struct DocumentsResult {
    bool ok = false;
    /// The JNI call itself failed (no context, the Kotlin method missing or throwing): the
    /// caller may fall back to Qt's content file engine. `ok` false without it: Android
    /// answered with an error (`error`: permission gone, document deleted…).
    bool bridgeFailed = false;
    QString error;
    QList<DocumentInfo> documents; ///< documentInfo(): one; listDocuments(): the folder's entries
};

/// A tapped reminder notification: the note to open and the reminder's line in it.
struct Activation
{
    QString path;
    int line = 0;
    bool isValid() const { return !path.isEmpty(); }
};

/**
 * Brulion's Android integration through JNI: storage and notification permissions, exact
 * alarms, the native reminder scheduler (AlarmManager — fires while the app is closed and
 * after a reboot) and taps on reminder notifications.
 *
 * Use from the GUI thread only, after QGuiApplication exists. Calls are synchronous JNI calls
 * (cheap; `request*` only post a dialog or settings screen to Android's main thread and return
 * at once — re-check the state on permissionsChanged()).
 */
class AndroidBridge final : public QObject
{
    Q_OBJECT

public:
    /// The bridge (created on first use, child of the application object).
    static AndroidBridge *instance();
    ~AndroidBridge() override;

    // All-files access: a vault folder on shared storage (e.g. a Syncthing folder).
    bool hasAllFilesAccess() const;
    void requestAllFilesAccess();

    // Notifications (Android 13+ runtime permission, or turned off in the settings).
    bool notificationPermission() const;
    /// Shows the system dialog, or the notification settings when it would not show any more.
    /// Returns the current state (true = nothing to ask).
    bool requestNotificationPermission();

    // Exact alarms (Android 12 needs the user's consent; 13+ grants USE_EXACT_ALARM).
    bool canScheduleExact() const;
    void requestExactAlarms();

    // Full-screen alarm screen over the lock screen (Android 14+ special access).
    bool canUseFullScreenIntent() const;
    void requestFullScreenIntent();

    /**
     * Replaces every armed reminder with @p items. Each item is a JSON object
     * `{id: int, title, body, at: epoch ms, alarm: bool, ringMinutes: int (alarms, 1–60,
     * default 10), path: vault-relative note, line: int}`; ids must be stable across calls
     * (re-arming an id replaces its alarm). Past items are skipped; snoozes made in the
     * notification survive unless their id is sent again.
     */
    ScheduleResult scheduleReminders(const QJsonArray &items);

    /**
     * Arms the end of an extension's timer (TimerAlarms.kt): @p item is one reminder object as
     * scheduleReminders() takes them, its id the timer's. Kept apart from the reminders — a
     * scheduleReminders() never drops it — until it comes due or cancelTimer(). `scheduled` is 1
     * when it was armed (0: its time has passed).
     */
    ScheduleResult scheduleTimer(const QJsonObject &item);
    /// Cancels the timer @p id armed by scheduleTimer(): its alarm and its notification.
    bool cancelTimer(int id);

    /// The notification tap not delivered through activated() yet (cold start); empty if none.
    /// Each tap is handed out once.
    Activation takeActivation();

    /// The share of another app not delivered through shared() yet (cold start: ShareActivity
    /// started the process), as JSON (notebook/share.h: `{"subject", "text", "dir", "files"}`);
    /// empty if none. Each share is handed out once.
    QByteArray takeShare();

    /**
     * The "Done" taps on reminder notifications and the alarm screen not handed over yet
     * (queued by DoneQueue.kt — while Brulion was closed, too): a JSON array of
     * `{key, local, path, line, title, day, vault}` (src/app/notify/androidpayload.h). Only the
     * taps of notebook @p vault (and those without one: reminders armed by an older version);
     * the others stay queued. Empty @p vault: all. Each tap is handed out once;
     * doneRequestsQueued() says when there may be new ones.
     */
    QJsonArray takeDoneRequests(const QString &vault = {});

    /**
     * Hands the home-screen widgets their snapshot (src/app/widgets/widgetsnapshot.h; Kotlin
     * keeps it in SharedPreferences and renders it while Brulion is closed) and refreshes every
     * placed widget. Returns how many widgets are placed, -1 when the call failed.
     */
    int updateWidgets(const QJsonObject &snapshot);

    /**
     * The entries quick add of a widget could not write itself (queued by WidgetInbox.kt — no
     * snapshot of the notebook yet, an I/O error): a JSON array of
     * `{id, kind, text, date, time, alarm, vault, added}` (src/app/widgets/widgetactions.h). Only
     * those of notebook @p vault (and those without one); the others stay queued. Each entry is
     * handed out once; widgetActionsQueued() says when there may be new ones.
     */
    QJsonArray takeWidgetActions(const QString &vault);
    /// Puts entries taken with takeWidgetActions() that the app could not write either back into
    /// the queue (same JSON; an entry with the same id is replaced), for the next try. Emits nothing.
    void requeueWidgetActions(const QJsonArray &actions);

    // The background check of the notes (docs/ANDROID.md "Checking notes in the background";
    // src/app/background/backgroundcheck.h, BackgroundCheck*.kt).

    /**
     * What the periodic background check works on while Brulion is closed: the notebook whose
     * reminders are armed, `{root, stateDir, vault, ringMinutes, language, intervalMinutes,
     * nextcloud?}` (background::Target), kept by the Kotlin side, which (re)schedules the system's
     * job for `intervalMinutes`; an empty object turns the check off. Returns `{"interval": n}`
     * (minutes, 0 = off) or `{"error": …}`; an empty object when the call failed.
     */
    QJsonObject setBackgroundCheck(const QJsonObject &target);
    /// The last check: `{at (epoch ms), ok, applied, reminders, sync, error, …}`; `{}` before the
    /// first one (the settings page).
    QJsonObject backgroundCheckStatus();
    /// In the check's own process (no bridge instance there): the target the app handed over last.
    static QJsonObject backgroundCheckTarget();
    /// In the check's own process: the check's result (background::Check), sent to the job in the
    /// app's main process, which arms its reminders.
    static void backgroundCheckFinished(const QJsonObject &result);

    // brulion:// addresses and automation intents (docs/ANDROID.md "Automation";
    // src/app/background/automationrun.h, Automation*.kt).

    /// What Android's background run of automation requests writes into: `{root, stateDir, name,
    /// vault, policy, language, followOutsideLinks, remindersOn}` (AppController::
    /// publishAutomationTarget()), kept by the Kotlin side; an empty object: no notebook.
    void setAutomationTarget(const QJsonObject &target);
    /// The addresses an intent or a link handed to the app while it started (cold start), in order.
    QStringList takeUris();
    /// In the automation process (no bridge instance there): the next job the Kotlin side queued
    /// (`{uri, id, target}`), {} when none waits.
    static QJsonObject takeAutomationJob();
    /// In the automation process: a job's result (AutomationRunner::run()), sent back to the
    /// receiver or activity that asked.
    static void automationFinished(const QJsonObject &result);

    /**
     * Saves @p data as @p name in the public Download folder through MediaStore (Android 10+,
     * API 29): no storage permission is needed — with scoped storage a plain file write there
     * fails without "All files access". The system adds " (1)" to a taken name (`name` of the
     * result). Android 9: `unsupported` (the Download folder is written as a file there).
     */
    DownloadResult saveToDownloads(const QString &name, const QString &mimeType, const QByteArray &data);

    /**
     * Offers the file at @p path to other apps through the system's share sheet (ACTION_SEND
     * with a content:// URI of Qt's FileProvider "<package>.qtprovider", read permission
     * granted to the receiver). The file must lie below the app's files dir (the provider's
     * only internal path). @p subject goes into EXTRA_SUBJECT (mail apps), @p chooserTitle
     * above the sheet. False when the intent could not be started.
     */
    bool shareFile(const QString &path, const QString &mimeType, const QString &subject, const QString &chooserTitle);

    /// What viewFile() did.
    enum class ViewResult { Started, NoApp, Failed, Copying };
    /**
     * Opens the file at @p path in the app the system has for @p mimeType (ACTION_VIEW, no
     * chooser: the system asks itself when there is no default) through a content:// URI of
     * Qt's FileProvider "<package>.qtprovider" with a read grant (OpenWith.kt). A file outside
     * the provider's roots (android/res/xml/brulion_provider_paths.xml: the app's files and cache,
     * the shared storage — not a memory card) is copied into the cache first, in the
     * background (Copying; the app opens when the copy is there). NoApp: no app opens the type
     * (the system's toast is not shown). The PDF viewer's "Open in another app"
     * (platform/openexternal.h). Static: needs no bridge instance.
     */
    static ViewResult viewFile(const QString &path, const QString &mimeType);
    /**
     * "Print…": the PDF at @p path (the app's cache; deleted when the print job is done with it)
     * in the system's print dialog as the job @p jobName — PrintManager with a PrintDocumentAdapter
     * copying the file (PdfPrint.kt), no WebView. False when the file is missing or the call
     * failed. Static: needs no bridge instance.
     */
    static bool printPdf(const QString &path, const QString &jobName);

    // Documents picked with the system's picker (content:// URIs) for imports: one
    // ContentResolver query per call. Static and thread-safe — import listings run on worker
    // threads (JNI attaches them); no bridge instance is needed. The bytes are read with QFile
    // on the URI (Qt's content file engine).

    /// Name, kind and size of a picked document, a picked tree (answered with its root
    /// document) or any openable content URI.
    static DocumentsResult documentInfo(const QString &uri);
    /// The entries of a folder document of a picked tree (one level).
    static DocumentsResult listDocuments(const QString &folderUri);

    // Sounds of reminders (kind 0) and alarms (kind 1): ReminderSounds.kt. A choice is
    // `{mode: "default" | "custom" | "vibrate" | "silent", uri, title}` (src/app/notify/
    // androidpayload.h); the Kotlin side keeps them in SharedPreferences (alarms ring while the
    // app is closed) and gives a kind whose sound changed a new notification channel.

    /// Applies `{reminder: choice, alarm: choice}`. Returns the kinds' channel ids now
    /// (`{"reminderChannel", "alarmChannel"}`), or `{"error": …}`; an empty object when the
    /// call failed.
    QJsonObject setReminderSounds(const QJsonObject &sounds);
    /// Opens the system's ringtone picker for `kind` showing `current`; the answer arrives as
    /// soundPicked() (nothing when cancelled). False when it could not be asked for.
    bool pickSound(int kind, const QJsonObject &current);
    /// Plays `{kind: "reminder" | "alarm", mode, uri}` for about three seconds (vibrates for
    /// "vibrate"). False when there is nothing to play.
    bool previewSound(const QJsonObject &choice);
    /// Opens the system's settings of the notification channel of `kind`.
    void openSoundSettings(int kind);

    /// Asks the keyboard observer (ImeInsets.kt) to report the keyboard's state and the system
    /// gesture insets again: they arrive as imeChanged() and systemGesturesChanged().
    void requestImeState();

    /// The system bars' icons over a window drawn behind them (Android 11+): dark over a light
    /// window (`light`), light over a dark one.
    void setSystemBarsLight(bool light);

    /// The window's rectangles (physical pixels) whose swipes are the app's, not the system's
    /// gesture navigation (Android 10+; the side panel drawer's handle). Empty: none.
    void setGestureExclusion(const QList<QRect> &rects);

    /// The screen does not turn off by itself while `on` (the activity's window keeps it on).
    static void setKeepScreenOn(bool on);
    /// An AI agent on another computer or the model on the device works for this device
    /// (platform::setAgentWork()): the foreground service AgentService.kt with its quiet ongoing
    /// notification (`title`, `text`, a bar at `progress` percent or none, the button `stop`) keeps
    /// the process, its network and the CPU (but while `waiting`: every turn waits on the user's
    /// answer) going, of the type `kind` says ("model": specialUse, else dataSync); `title` ""
    /// ends it. Its button: agentStopRequested().
    static void setAgentWork(const QString &title, const QString &text, const QString &stop, bool waiting,
                             int progress = -1, const QString &kind = QString());

    // A photo from the camera (kind 0) and dictation (kind 1) for the AI chat: the system's camera
    // app and speech recognizer (MediaCapture.kt; src/platform/capture.h).

    /// Does the device have an app for `kind`?
    bool canCapture(int kind) const;
    /// Starts the speech recognizer (`language`: BCP 47); the result arrives as captured(1, …).
    /// False when it could not be asked.
    bool capture(int kind, const QString &language);
    /// Starts the camera app for a photo for `purpose` in the notebook `notebook`, both kept with
    /// the photo in the app's cache (cache/camera/photos.json) before the camera starts; the photo
    /// waits there for takePhotos() — over the end of this process too. captured(0, …) follows
    /// while the process lives. False when it could not be asked.
    bool takePhoto(const QString &notebook, const QString &purpose);
    /// The photos taken for `notebook` (and for none) not handed out yet, oldest first, as
    /// [{file, notebook, purpose}] — removed from the cache's list: each is handed out once (its
    /// file is the caller's then). Those of other notebooks wait.
    QJsonArray takePhotos(const QString &notebook);
    /// The app lock's flags on the activity's window (platform::setSecureWindow): FLAG_SECURE while
    /// `secure`; the recent apps' preview left out while `hideRecents` (Android 13+). Set again for
    /// an activity made anew (AppLock.kt).
    static void setSecureWindow(bool secure, bool hideRecents);
    /// The phone has a screen lock or biometrics the app lock may ask for (AppLock.kt).
    static bool deviceAuthAvailable();
    /// BiometricPrompt: the phone's biometrics or its screen lock (AppLock.kt); deviceAuthFinished()
    /// follows. False when it could not be shown.
    bool requestDeviceAuth(const QString &title, const QString &subtitle, const QString &cancel);
    /// Copies `text` as sensitive (Android 13+: no clipboard preview, no keyboard suggestion).
    static bool copySensitiveText(const QString &text);

Q_SIGNALS:
    /// A reminder notification (or "Open note" on the alarm screen) was tapped.
    void activated(const QString &path, int line);
    /// Another app shared text or files with Brulion ("Share → Brulion": ShareActivity.kt
    /// copied the files to files/share-in/<stamp>/); `json` as takeShare() gives it.
    void shared(const QByteArray &json);
    /// A brulion:// address came from a link or an automation intent (AutomationActivity.kt): the
    /// app checks it as any link's (AppController::receiveUri, origin "android").
    void uriReceived(const QString &uri);
    /// A permission may have changed (dialog answered, or the app returned to the front).
    void permissionsChanged();
    /// The system is low on memory (onTrimMemory: running low, critical, or complete).
    void lowOnMemory();
    /// "Done" was tapped (or the app returned to the front): takeDoneRequests() may have
    /// some. Also emitted once after start-up, from the event loop.
    void doneRequestsQueued();
    /// Quick add of a widget queued an entry for the app (or the app returned to the front, or
    /// it started): takeWidgetActions() may have some.
    void widgetActionsQueued();
    /// Quick add of a widget wrote @p path (absolute) itself while the app runs (delivered when
    /// Qt's event loop runs again, on return to the front; the notebook is read again then
    /// anyway): a provisional reminder it armed gives way to the app's set.
    void widgetNoteWritten(const QString &path);
    /// The ringtone picker of pickSound() answered: `choice` is `{mode, uri, title}` or
    /// `{"error": …}` (no picker on this phone).
    void soundPicked(int kind, const QJsonObject &choice);
    /// capture() or takePhoto() of `kind` ended: dictation's {text}, {cancelled: true} or {error}; a
    /// photo's {taken: true} (takePhotos() hands it out), or {purpose, cancelled: true} / {purpose,
    /// error}.
    void captured(int kind, const QJsonObject &result);
    /// The on-screen keyboard covers `overlap` physical pixels of Qt's view (0: hidden, or the
    /// window was resized above it); `shown` while it is up or coming up; `animating` for every
    /// frame of its slide (Android 11+), then once more settled (ImeInsets.kt; KeyboardInsets).
    void imeChanged(int overlap, bool shown, bool animating);
    /// The phone's biometrics or screen lock answered requestDeviceAuth(): `ok`, else `error` (the
    /// system's message; "" when the user cancelled).
    void deviceAuthFinished(bool ok, const QString &error);
    /// The system keeps `left` and `right` physical pixels of Qt's view at its edges for its own
    /// swipes (gesture navigation's "back"; 0 with buttons) (ImeInsets.kt; GestureInsets).
    void systemGesturesChanged(int left, int right);
    /// Stop in the notification of setAgentWork(): the turns of agents on another computer end.
    void agentStopRequested();

private:
    explicit AndroidBridge(QObject *parent);
    void deliverPendingActivation();
    void deliverPendingShare();
    void deliverPendingUris();
};

} // namespace brulion::platform
