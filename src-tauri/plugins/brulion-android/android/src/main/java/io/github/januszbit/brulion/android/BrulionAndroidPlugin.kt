// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

package io.github.januszbit.brulion.android

import android.Manifest
import android.app.Activity
import android.app.Application
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.content.SharedPreferences
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.graphics.Color
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.os.Handler
import android.os.Looper
import android.provider.MediaStore
import android.provider.Settings
import android.util.Log
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import android.webkit.JavascriptInterface
import android.webkit.WebView
import androidx.activity.result.ActivityResult
import androidx.annotation.RequiresApi
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import androidx.core.content.FileProvider
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import app.tauri.PermissionState
import app.tauri.annotation.ActivityCallback
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.Permission
import app.tauri.annotation.PermissionCallback
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Channel
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSArray
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import org.json.JSONException
import org.json.JSONObject
import java.io.File
import java.util.Locale
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.Executor
import java.util.concurrent.Executors
import java.util.concurrent.RejectedExecutionException
import java.util.concurrent.ScheduledExecutorService
import java.util.concurrent.ScheduledFuture
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean

private const val ALIAS_NOTIFICATIONS = "notifications"
private const val ALIAS_STORAGE = "storage"

private const val EVENT_ACTIVATED = "notification-activated"
private const val EVENT_SHARE_RECEIVED = "share-received"
private const val EVENT_AUTOMATION_URI = "automation-uri"
private const val EVENT_WIDGET_INBOX = "widget-inbox-updated"
private const val EVENT_AGENT_STOP = "agent-stop-requested"
private const val JS_AUTOMATION_INTERFACE = "__BRULION_ANDROID_AUTOMATION__"

private const val PLUGIN_PREFS = "io.github.januszbit.brulion.android.plugin"
private const val KEY_PENDING_RINGTONE_KIND = "pendingRingtoneKind"
private const val KEY_CAMERA_PHOTOS = "cameraPhotos"

private const val TAG = "BrulionAndroid"

/** How long the page of a destroyed window lives on to send its last saves. */
private const val OLD_PAGE_GRACE_MS = 1_000L

/**
 * Work the plugin hands to its `worker` executor instead of doing it on the UI thread, such as
 * the notification channels and launcher shortcuts `load` used to set up before the WebView's
 * first frame (Binder calls to system services).
 *
 * [run] returns at once; the tasks run one after another on one of the executor's threads. A
 * task that fails is reported to `onError` and the next one still runs; when the executor no
 * longer takes work (the activity was destroyed and `worker` shut down) or its thread is
 * interrupted (`shutdownNow`), the rest is reported or dropped instead of crashing the app.
 */
internal object OffMainThread {
  class Task(val name: String, val body: () -> Unit)

  /** Returns false when [executor] refused the work (it has been shut down). */
  fun run(executor: Executor, tasks: List<Task>, onError: (String, Throwable) -> Unit): Boolean {
    if (tasks.isEmpty()) return true
    return try {
      executor.execute { runAll(tasks, onError) }
      true
    } catch (e: RejectedExecutionException) {
      onError(tasks.joinToString { it.name }, e)
      false
    }
  }

  private fun runAll(tasks: List<Task>, onError: (String, Throwable) -> Unit) {
    for (task in tasks) {
      if (Thread.currentThread().isInterrupted) return
      try {
        task.body()
      } catch (e: VirtualMachineError) {
        throw e
      } catch (e: Throwable) {
        try {
          onError(task.name, e)
        } catch (_: Throwable) {
          // Reporting must never take the worker thread (and with it the app) down.
        }
      }
    }
  }
}

@InvokeArg
class ReminderArg {
  var id: Int = 0
  var title: String = ""
  var body: String = ""
  var at: Long = 0
  var alarm: Boolean = false
  var path: String = ""
  var line: Int = 0
  var ringMinutes: Int? = null

  internal fun toReminder(): Reminder =
    Reminder(
      id = id,
      title = title,
      body = body,
      at = at,
      alarm = alarm,
      path = path,
      line = line,
      ringMinutes = RingTimeout.minutes(ringMinutes?.toLong())
    )
}

/**
 * `AndroidReminderSettings` of the IPC contract: the reminder settings of the app the native side
 * applies itself. Every field is optional; one left out keeps what the phone has.
 */
@InvokeArg
class ReminderSettingsArg {
  /** Minutes "Snooze" sleeps (clamped to 1..[ReminderSettings.MAX_SNOOZE_MINUTES]). */
  var snoozeMinutes: Int? = null

  /** "Show missed reminders": reminders that came due while the phone was off are still shown. */
  var notifyMissed: Boolean? = null

  /** Sound mode of reminders: `default`, `custom`, `vibrate` or `silent` ([SoundChoice.withMode]). */
  var reminderSound: String? = null

  /** Sound mode of alarms, as [reminderSound]. */
  var alarmSound: String? = null
}

@InvokeArg
class ScheduleRemindersArgs {
  var items: Array<ReminderArg> = emptyArray()

  /** The app's reminder settings, sent along so the phone has them before it arms the set. */
  var settings: ReminderSettingsArg? = null
}

@InvokeArg
class ScheduleTimerArgs {
  var id: Int = 0
  var key: String = ""
  var title: String = ""
  var body: String = ""
  var at: Long = 0
  var vault: String = ""
  var path: String = ""

  internal fun toTimerAlarm(): TimerAlarm =
    TimerAlarm(id = id, key = key, title = title, body = body, at = at, vault = vault, path = path)
}

@InvokeArg
class CancelTimerArgs {
  var id: Int = 0
}

@InvokeArg
class ShowExtensionNotificationArgs {
  var id: Int = 0
  var title: String = ""
  var body: String = ""
  var path: String = ""
}

@InvokeArg
class SystemBarsArgs {
  var light: Boolean = false
  var background: String? = null
}

@InvokeArg
class BackHandlerArgs {
  var enabled: Boolean = false
}

@InvokeArg
class NotificationChannelArgs {
  var channel: String = ReminderNotifier.CHANNEL_REMINDERS
}

@InvokeArg
class PublishWidgetSnapshotArgs {
  var json: String = ""
}

@InvokeArg
class TakeWidgetInboxArgs {
  var vault: String? = null
}

@InvokeArg
class AckWidgetInboxArgs {
  var ids: Array<String> = emptyArray()
}

@InvokeArg
class WidgetStatusArgs {
  var vault: String? = null
}

@InvokeArg
class RefreshShortcutsArgs {
  var todayLabel: String? = null
  var noteLabel: String? = null
  var taskLabel: String? = null
  var searchLabel: String? = null
  /** The app's language (`en`, `pl`, `de`) for the rest of the native texts ([AppLanguage]). */
  var language: String? = null
}

@InvokeArg
class SecureWindowArgs {
  var secure: Boolean = false
  var hideRecents: Boolean = false
}

@InvokeArg
class BiometricAuthArgs {
  var title: String = ""
  var subtitle: String? = null
  var cancelLabel: String? = null
}

@InvokeArg
class SensitiveClipboardArgs {
  var text: String = ""
}

@InvokeArg
class BackgroundCheckArgs {
  var enabled: Boolean = false
  var intervalMinutes: Int? = null
}

@InvokeArg
class AgentServiceArgs {
  var active: Boolean = false
  var title: String? = null
  var body: String? = null
  var stop: String? = null
  var kind: String? = null
  var count: Int? = null
}

@InvokeArg
class SafListTreeArgs {
  var treeUri: String = ""
}

@InvokeArg
class SafSyncFolderArgs {
  var treeUri: String = ""
  var localDir: String = ""
  var direction: String? = null
}

@InvokeArg
class PickRingtoneArgs {
  var kind: String = "reminder"
  var currentUri: String? = null
  var reset: Boolean = false
}

@InvokeArg
class OpenWithFileArgs {
  var path: String = ""
  var mime: String? = null
}

@InvokeArg
class CopyImageClipboardArgs {
  var path: String = ""
  var mime: String? = null
  var label: String? = null
}

@InvokeArg
class ShareFileArgs {
  var path: String = ""
  var mime: String? = null
  var title: String? = null
  var chooserTitle: String? = null
}

@InvokeArg
class PrintPdfArgs {
  var path: String = ""
  var jobName: String? = null
}

@InvokeArg
class CaptureCameraPhotoArgs {
  var destDir: String = ""
}

@InvokeArg
class AddListenerArgs {
  lateinit var event: String
  lateinit var handler: Channel
}

@InvokeArg
class RemoveListenerArgs {
  lateinit var event: String
  var channelId: Long = 0
}

@InvokeArg
class EncodeWavToM4aArgs {
  var wavPath: String = ""
  var m4aPath: String = ""
}

@InvokeArg
class NativeSpellCheckArgs {
  var language: String = "en"
  var text: String = ""
}

/**
 * Brulion's Android plugin (`brulion-android`). Commands are invoked from Rust
 * (`src-tauri/plugins/brulion-android/src/mobile.rs`).
 *
 * The plugin outlives its window. After a change the activity does not handle itself (navigation
 * mode, a new system palette) Android destroys the activity and makes a new one, wry loads the
 * page in a new WebView, and Tauri keeps this instance: [load] then runs again and moves
 * everything that belongs to a window ([activity], insets, Back, the bars, App Lock) to the new one.
 */
@TauriPlugin(
  permissions = [
    Permission(strings = [Manifest.permission.POST_NOTIFICATIONS], alias = ALIAS_NOTIFICATIONS),
    Permission(
      strings = [Manifest.permission.READ_EXTERNAL_STORAGE, Manifest.permission.WRITE_EXTERNAL_STORAGE],
      alias = ALIAS_STORAGE
    )
  ]
)
class BrulionAndroidPlugin(firstActivity: Activity) : Plugin(firstActivity) {
  private var activity: Activity = firstActivity
  private val pageEvents = PageEvents()
  /** What comes from outside waits until then: a window behind others may be made anew on its return. */
  @Volatile private var resumed = false
  private var systemBars: SystemBarsArgs? = null
  private var pendingActivation: JSObject? = null
  private var hostWebView: WebView? = null
  private var insetsObserver: AndroidInsetsObserver? = null
  private var backHandler: AndroidBackHandler? = null
  private var lifecycleCallbacks: Application.ActivityLifecycleCallbacks? = null
  private var pendingRingtoneKind: SoundKind = SoundKind.REMINDER
  private var pendingCameraFile: File? = null
  private val worker = Executors.newCachedThreadPool()
  private val shortcutsLock = Any()
  private var shortcutsLabelled = false
  private val automationJsBridge = AutomationJsBridge(automationCalls)

  override fun load(webView: WebView) {
    super.load(webView)
    val firstWindow = lifecycleCallbacks == null
    (webView.context as? Activity)?.let { activity = it }
    hostWebView = webView
    resumed = (activity as? LifecycleOwner)?.lifecycle?.currentState?.isAtLeast(Lifecycle.State.RESUMED) == true
    webView.addJavascriptInterface(automationJsBridge, JS_AUTOMATION_INTERFACE)
    synchronized(pluginLock) { activePlugin = this }
    configureNativeChrome(webView)
    applySystemBars(light = systemBars?.light ?: !isSystemDark(), background = systemBars?.background)
    registerLifecycleCallbacks()
    if (!firstWindow) {
      // The page takes over what waits for it itself (`take_activation` and the like), and the
      // activity's intent is the one the app was started with, answered long ago.
      AppLock.moveTo(activity)
      return
    }
    activationFrom(activity.intent)?.let { deliver(it) }
    flushPendingBridgeQueues()
    // Binder calls to NotificationManager / ShortcutManager (and the sound settings read from
    // disk) wait on `worker`, so the WebView's first frame does not wait for them.
    OffMainThread.run(
      worker,
      listOf(
        OffMainThread.Task("notification channels") { ReminderNotifier.ensureChannels(activity) },
        OffMainThread.Task("launcher shortcuts") { publishDefaultShortcuts() }
      ),
      this::logOffMainThreadFailure
    )
  }

  /** Publishes the launcher shortcuts with their default labels, unless the app has already
   * published them with its own (`refreshShortcuts`): the deferred start never overwrites them. */
  private fun publishDefaultShortcuts() {
    synchronized(shortcutsLock) {
      if (!shortcutsLabelled) QuickEntry.publishShortcuts(activity)
    }
  }

  private fun logOffMainThreadFailure(what: String, error: Throwable) {
    Log.w(TAG, "$what failed off the main thread", error)
  }

  private fun pluginPrefs(): SharedPreferences =
    activity.applicationContext.getSharedPreferences(PLUGIN_PREFS, Context.MODE_PRIVATE)

  private fun registerLifecycleCallbacks() {
    lifecycleCallbacks?.let { activity.application?.unregisterActivityLifecycleCallbacks(it) }
    val window = activity
    val cb = object : Application.ActivityLifecycleCallbacks {
      override fun onActivityCreated(a: Activity, savedInstanceState: Bundle?) = Unit
      override fun onActivityStarted(a: Activity) = Unit
      override fun onActivityResumed(a: Activity) {
        if (a === window) {
          AppLock.apply(a)
          backHandler?.onActivityResumed()
          resumed = true
          flushPendingBridgeQueues()
        }
      }
      override fun onActivityPaused(a: Activity) {
        if (a === window) {
          resumed = false
          AppLock.paused(a)
        }
      }
      override fun onActivityStopped(a: Activity) = Unit
      override fun onActivitySaveInstanceState(a: Activity, outState: Bundle) = Unit
      override fun onActivityDestroyed(a: Activity) {
        if (a === window) {
          a.application?.unregisterActivityLifecycleCallbacks(this)
          leaveWindow(madeAnew = a.isChangingConfigurations)
        }
      }
    }
    lifecycleCallbacks = cb
    activity.application?.registerActivityLifecycleCallbacks(cb)
  }

  /** The window is gone. With [madeAnew] another one follows, and [load] with it. */
  private fun leaveWindow(madeAnew: Boolean) {
    insetsObserver?.detach()
    insetsObserver = null
    backHandler?.detach()
    backHandler = null
    resumed = false
    pageEvents.pageGone()
    SpellCheck.closeAll()
    val oldPage = hostWebView
    hostWebView = null
    val clearedActive = synchronized(pluginLock) {
      if (activePlugin === this@BrulionAndroidPlugin) {
        activePlugin = null
        true
      } else {
        false
      }
    }
    if (clearedActive) {
      automationCalls.drainUnavailable()
    }
    if (madeAnew) {
      // Tauri loads a plugin once unless told that it is not loaded.
      handle?.loaded = false
      oldPage?.let { retire(it) }
    } else {
      worker.shutdownNow()
    }
  }

  /**
   * Has the page of a destroyed window hand over what is typed in it, then ends it. Nothing tells
   * that page that it is off the screen (it stays "visible", its timers go on), so without this it
   * lives until the garbage collector takes it.
   *
   * It gets no answers any more: wry sends them to the new page. And it is told only after Android
   * is done with the change: wry's queue to this thread holds 8 messages, and a full one stops the
   * thread for ever when wry itself sends the new window's WebView through it.
   */
  private fun retire(page: WebView) {
    val handler = Handler(Looper.getMainLooper())
    handler.post { page.evaluateJavascript(PageEvents.RETIRE_SCRIPT, null) }
    handler.postDelayed({
      (page.parent as? ViewGroup)?.removeView(page)
      page.destroy()
    }, OLD_PAGE_GRACE_MS)
  }

  private fun isSystemDark(): Boolean =
    (activity.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK) ==
      Configuration.UI_MODE_NIGHT_YES

  @Suppress("DEPRECATION")
  private fun configureNativeChrome(webView: WebView) {
    webView.isVerticalScrollBarEnabled = false
    webView.isHorizontalScrollBarEnabled = false
    webView.overScrollMode = View.OVER_SCROLL_NEVER
    webView.setBackgroundColor(parseBackgroundColor(null, light = !isSystemDark()))
    webView.settings.textZoom = 100

    activity.runOnUiThread {
      activity.window?.setSoftInputMode(
        WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE or
          WindowManager.LayoutParams.SOFT_INPUT_STATE_UNCHANGED,
      )
      insetsObserver?.detach()
      insetsObserver = AndroidInsetsObserver(activity, webView).also { it.attach() }
      backHandler?.detach()
      backHandler = AndroidBackHandler(activity, webView).also { it.attach() }
    }
  }

  @Suppress("DEPRECATION")
  private fun applySystemBars(light: Boolean, background: String?) {
    val bgColor = parseBackgroundColor(background, light)
    activity.runOnUiThread {
      val window = activity.window ?: return@runOnUiThread
      WindowCompat.setDecorFitsSystemWindows(window, false)
      window.decorView.setBackgroundColor(bgColor)
      hostWebView?.setBackgroundColor(bgColor)
      if (Build.VERSION.SDK_INT < Build.VERSION_CODES.VANILLA_ICE_CREAM) {
        window.statusBarColor = Color.TRANSPARENT
        window.navigationBarColor = Color.TRANSPARENT
      }
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
        window.isNavigationBarContrastEnforced = false
      }
      WindowCompat.getInsetsController(window, window.decorView).run {
        isAppearanceLightStatusBars = light
        isAppearanceLightNavigationBars = light
      }
      ViewCompat.requestApplyInsets(window.decorView)
      insetsObserver?.reportNow(force = true)
    }
  }

  private fun parseBackgroundColor(raw: String?, light: Boolean): Int {
    val fallback = if (light) Color.rgb(0xFB, 0xFC, 0xFD) else Color.BLACK
    val trimmed = raw?.trim().orEmpty()
    if (trimmed.isEmpty()) return fallback
    return try {
      Color.parseColor(trimmed)
    } catch (_: IllegalArgumentException) {
      fallback
    }
  }

  /** The listeners are kept in [pageEvents] and not by Tauri, whose list outlives the page. */
  override fun registerListener(invoke: Invoke) {
    val args = invoke.parseArgs(AddListenerArgs::class.java)
    pageEvents.add(args.event, args.handler.id, args.handler::send)
    invoke.resolve()
    flushPendingBridgeQueues()
  }

  override fun removeListener(invoke: Invoke) {
    val args = invoke.parseArgs(RemoveListenerArgs::class.java)
    pageEvents.remove(args.event, args.channelId)
    invoke.resolve()
  }

  override fun onNewIntent(intent: Intent) {
    super.onNewIntent(intent)
    activationFrom(intent)?.let { deliver(it) }
  }

  /** Gives the page the tapped reminder, shared text or link that waits, once its window is in front. */
  private fun flushPendingBridgeQueues() {
    if (!resumed) return
    synchronized(pluginLock) {
      pendingActivation?.let { if (pageEvents.send(EVENT_ACTIVATED, it)) pendingActivation = null }
      pendingShareJson?.let {
        if (pageEvents.send(EVENT_SHARE_RECEIVED, JSObject().apply { put("json", it) })) pendingShareJson = null
      }
      pendingAutomationUri?.let {
        if (pageEvents.send(EVENT_AUTOMATION_URI, JSObject().apply { put("uri", it) })) pendingAutomationUri = null
      }
    }
  }

  // ---------------------------------------------------------------------------------------------
  // Permissions (All files, Notifications, Full-screen intent, Exact alarms)
  // ---------------------------------------------------------------------------------------------

  @Command
  fun hasAllFilesAccess(invoke: Invoke) {
    invoke.resolve(granted(allFilesGranted()))
  }

  @Command
  fun requestAllFilesAccess(invoke: Invoke) {
    when {
      allFilesGranted() -> invoke.resolve()
      Build.VERSION.SDK_INT >= Build.VERSION_CODES.R -> {
        startFirst(
          Intent(Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION, packageUri()),
          Intent(Settings.ACTION_MANAGE_ALL_FILES_ACCESS_PERMISSION),
          appDetailsIntent()
        )
        invoke.resolve()
      }
      getPermissionState(ALIAS_STORAGE) == PermissionState.DENIED -> {
        startFirst(appDetailsIntent())
        invoke.resolve()
      }
      else -> requestPermissionForAlias(ALIAS_STORAGE, invoke, "storagePermissionCallback")
    }
  }

  @PermissionCallback
  private fun storagePermissionCallback(invoke: Invoke) {
    invoke.resolve()
  }

  private fun allFilesGranted(): Boolean =
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
      Environment.isExternalStorageManager()
    } else {
      ContextCompat.checkSelfPermission(activity, Manifest.permission.WRITE_EXTERNAL_STORAGE) ==
        PackageManager.PERMISSION_GRANTED
    }

  @Command
  fun notificationPermission(invoke: Invoke) {
    invoke.resolve(granted(notificationsEnabled()))
  }

  @Command
  fun requestNotificationPermission(invoke: Invoke) {
    when {
      notificationsEnabled() -> invoke.resolve(granted(true))
      Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
        getPermissionState(ALIAS_NOTIFICATIONS) != PermissionState.DENIED &&
        ContextCompat.checkSelfPermission(activity, Manifest.permission.POST_NOTIFICATIONS) !=
        PackageManager.PERMISSION_GRANTED ->
        requestPermissionForAlias(ALIAS_NOTIFICATIONS, invoke, "notificationPermissionCallback")
      else -> {
        openNotificationSettings()
        invoke.resolve(granted(false))
      }
    }
  }

  @PermissionCallback
  private fun notificationPermissionCallback(invoke: Invoke) {
    invoke.resolve(granted(notificationsEnabled()))
  }

  private fun notificationsEnabled(): Boolean = NotificationManagerCompat.from(activity).areNotificationsEnabled()

  private fun openNotificationSettings() {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
      startFirst(notificationSettingsIntent(), appDetailsIntent())
    } else {
      startFirst(appDetailsIntent())
    }
  }

  @Command
  fun canUseFullScreenIntent(invoke: Invoke) {
    invoke.resolve(granted(ReminderNotifier.canUseFullScreenIntent(activity)))
  }

  @Command
  fun requestFullScreenIntent(invoke: Invoke) {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE &&
      !ReminderNotifier.canUseFullScreenIntent(activity)
    ) {
      startFirst(
        Intent(Settings.ACTION_MANAGE_APP_USE_FULL_SCREEN_INTENT, packageUri()),
        notificationSettingsIntent(),
        appDetailsIntent()
      )
    }
    invoke.resolve()
  }

  @Command
  fun canScheduleExact(invoke: Invoke) {
    invoke.resolve(granted(AlarmScheduler.canScheduleExact(activity)))
  }

  @Command
  fun requestExactAlarms(invoke: Invoke) {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S && !AlarmScheduler.canScheduleExact(activity)) {
      startFirst(Intent(Settings.ACTION_REQUEST_SCHEDULE_EXACT_ALARM, packageUri()), appDetailsIntent())
    }
    invoke.resolve()
  }

  @Command
  fun isIgnoringBatteryOptimizations(invoke: Invoke) {
    invoke.resolve(granted(BatteryOptimization.isIgnoring(activity)))
  }

  @Command
  fun openBatteryOptimizationSettings(invoke: Invoke) {
    BatteryOptimization.open(activity)
    invoke.resolve()
  }

  // ---------------------------------------------------------------------------------------------
  // Reminders & Chrome
  // ---------------------------------------------------------------------------------------------

  @Command
  fun scheduleReminders(invoke: Invoke) {
    try {
      val args = invoke.parseArgs(ScheduleRemindersArgs::class.java)
      // First: whether missed reminders are shown decides what this very pass shows.
      args.settings?.let { applyReminderSettings(it) }
      val result = AlarmScheduler.replaceAll(activity, args.items.map { it.toReminder() })
      val answer = JSObject()
      answer.put("scheduled", result.scheduled)
      answer.put("exact", result.exact)
      invoke.resolve(answer)
    } catch (e: Exception) {
      invoke.reject("scheduleReminders failed: ${e.message}", e)
    }
  }

  /**
   * Keeps the app's reminder settings for the native side: the snooze length and the missed
   * toggle ([ReminderSettingsStore]), the Silent / Vibrate sound modes ([ReminderSounds.applyMode]).
   * A setting the phone refuses is logged and left as it was: the reminders are armed either way.
   */
  private fun applyReminderSettings(settings: ReminderSettingsArg) {
    try {
      ReminderSettingsStore.of(activity).update(settings.snoozeMinutes?.toLong(), settings.notifyMissed)
      ReminderSounds.applyMode(activity, SoundKind.REMINDER, settings.reminderSound)
      ReminderSounds.applyMode(activity, SoundKind.ALARM, settings.alarmSound)
    } catch (e: RuntimeException) {
      Log.w(TAG, "could not apply the reminder settings", e)
    }
  }

  /**
   * Rust-only command invoked from `src-tauri/src/extensions_vm.rs` to arm an isolated extension
   * timer alarm via `AlarmManager` (never exposed in `permissions/default.toml`).
   */
  @Command
  fun scheduleTimer(invoke: Invoke) {
    try {
      val args = invoke.parseArgs(ScheduleTimerArgs::class.java)
      val result = TimerAlarms.schedule(activity, args.toTimerAlarm())
      val answer = JSObject()
      answer.put("scheduled", result.scheduled)
      answer.put("exact", result.exact)
      invoke.resolve(answer)
    } catch (e: Exception) {
      invoke.reject("scheduleTimer failed: ${e.message}", e)
    }
  }

  /**
   * Rust-only command invoked from `src-tauri/src/extensions_vm.rs` to cancel an extension timer
   * alarm and dismiss its notification.
   */
  @Command
  fun cancelTimer(invoke: Invoke) {
    try {
      val args = invoke.parseArgs(CancelTimerArgs::class.java)
      TimerAlarms.cancel(activity, args.id)
      invoke.resolve()
    } catch (e: Exception) {
      invoke.reject("cancelTimer failed: ${e.message}", e)
    }
  }

  /**
   * Rust-only command invoked from `src-tauri/src/extensions_vm.rs` to post an immediate
   * `brulion.notify` notification. Returns `{ shown: false }` honestly when disallowed or locked.
   */
  @Command
  fun showExtensionNotification(invoke: Invoke) {
    try {
      val args = invoke.parseArgs(ShowExtensionNotificationArgs::class.java)
      val shown = TimerAlarms.showExtensionNotification(activity, args.id, args.title, args.body, args.path)
      val answer = JSObject()
      answer.put("shown", shown)
      invoke.resolve(answer)
    } catch (e: Exception) {
      invoke.reject("showExtensionNotification failed: ${e.message}", e)
    }
  }

  @Command
  fun openNotificationChannel(invoke: Invoke) {
    try {
      val args = invoke.parseArgs(NotificationChannelArgs::class.java)
      val channelId =
        when (args.channel.trim().lowercase(Locale.ROOT)) {
          ReminderNotifier.CHANNEL_ALARMS, "alarm" -> ReminderSounds.channelId(activity, SoundKind.ALARM)
          ReminderNotifier.CHANNEL_MISSED_ALARMS, "missed_alarms", "missed" -> ReminderNotifier.CHANNEL_MISSED_ALARMS
          else -> ReminderSounds.channelId(activity, SoundKind.REMINDER)
        }
      ReminderNotifier.ensureChannels(activity)
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
        startFirst(
          Intent(Settings.ACTION_CHANNEL_NOTIFICATION_SETTINGS)
            .putExtra(Settings.EXTRA_APP_PACKAGE, activity.packageName)
            .putExtra(Settings.EXTRA_CHANNEL_ID, channelId),
          notificationSettingsIntent(),
          appDetailsIntent()
        )
      } else {
        startFirst(appDetailsIntent())
      }
      invoke.resolve()
    } catch (e: Exception) {
      invoke.reject("openNotificationChannel failed: ${e.message}", e)
    }
  }

  @Command
  fun takeActivation(invoke: Invoke) {
    val activation = synchronized(pluginLock) { pendingActivation.also { pendingActivation = null } }
    invoke.resolve(activation ?: JSObject())
  }

  @Command
  fun setSystemBars(invoke: Invoke) {
    try {
      val args = invoke.parseArgs(SystemBarsArgs::class.java)
      systemBars = args
      applySystemBars(args.light, args.background)
      invoke.resolve()
    } catch (e: Exception) {
      invoke.reject("setSystemBars failed: ${e.message}", e)
    }
  }

  @Command
  fun setBackHandlerEnabled(invoke: Invoke) {
    try {
      val args = invoke.parseArgs(BackHandlerArgs::class.java)
      backHandler?.setEnabled(args.enabled)
      invoke.resolve()
    } catch (e: Exception) {
      invoke.reject("setBackHandlerEnabled failed: ${e.message}", e)
    }
  }

  // ---------------------------------------------------------------------------------------------
  // Widgets & Quick-add Inbox
  // ---------------------------------------------------------------------------------------------

  @Command
  fun publishWidgetSnapshot(invoke: Invoke) {
    try {
      val args = invoke.parseArgs(PublishWidgetSnapshotArgs::class.java)
      WidgetStore.saveSnapshot(activity, args.json)
      val counts = WidgetUpdater.refreshAll(activity)
      val answer = JSObject()
      answer.put("updated", true)
      answer.put("tasksWidgets", counts.tasks)
      answer.put("calendarWidgets", counts.calendar)
      answer.put("notesWidgets", counts.notes)
      invoke.resolve(answer)
    } catch (e: Exception) {
      invoke.reject("publishWidgetSnapshot failed: ${e.message}", e)
    }
  }

  /** Reads what is queued for a notebook. Nothing is removed until [ackWidgetInbox] names it. */
  @Command
  fun takeWidgetInbox(invoke: Invoke) {
    try {
      val args = invoke.parseArgs(TakeWidgetInboxArgs::class.java)
      val vault = args.vault.orEmpty()
      val actions = WidgetInbox.peek(activity, vault)
      val done = DoneQueue.peek(activity, vault)
      val doneItems = JSArray()
      for (request in done) doneItems.put(request.toDoneItem())
      val answer = JSObject()
      answer.put("actionsJson", WidgetInbox.payload(actions))
      answer.put("doneItems", doneItems)
      answer.put("pendingCount", actions.size + done.size)
      invoke.resolve(answer)
    } catch (e: Exception) {
      invoke.reject("takeWidgetInbox failed: ${e.message}", e)
    }
  }

  /** Removes the entries the app has saved (or the user discarded) from the queues. */
  @Command
  fun ackWidgetInbox(invoke: Invoke) {
    try {
      val ids = invoke.parseArgs(AckWidgetInboxArgs::class.java).ids.toSet()
      val answer = JSObject()
      answer.put("removed", WidgetInbox.acknowledge(activity, ids) + DoneQueue.acknowledge(activity, ids))
      invoke.resolve(answer)
    } catch (e: Exception) {
      invoke.reject("ackWidgetInbox failed: ${e.message}", e)
    }
  }

  @Command
  fun widgetStatus(invoke: Invoke) {
    try {
      val counts = WidgetUpdater.counts(activity)
      val vault = invoke.parseArgs(WidgetStatusArgs::class.java).vault.orEmpty()
      val pending = WidgetInbox.peek(activity, vault).size + DoneQueue.peek(activity, vault).size
      val lastPublished = WidgetStore.lastPublishedAt(activity)
      val answer = JSObject()
      answer.put("tasksCount", counts.tasks)
      answer.put("calendarCount", counts.calendar)
      answer.put("notesCount", counts.notes)
      answer.put("pendingInbox", pending)
      if (!lastPublished.isNullOrEmpty()) answer.put("lastPublishedAt", lastPublished)
      invoke.resolve(answer)
    } catch (e: Exception) {
      invoke.reject("widgetStatus failed: ${e.message}", e)
    }
  }

  // ---------------------------------------------------------------------------------------------
  // Share Target, Automation Deep Links & Launcher Shortcuts
  // ---------------------------------------------------------------------------------------------

  @Command
  fun takeSharePayload(invoke: Invoke) {
    val json = synchronized(pluginLock) {
      val current = pendingShareJson
      pendingShareJson = null
      current
    }
    val answer = JSObject()
    if (json != null) answer.put("json", json)
    invoke.resolve(answer)
  }

  @Command
  fun takeAutomationUri(invoke: Invoke) {
    val uri = synchronized(pluginLock) {
      val current = pendingAutomationUri
      pendingAutomationUri = null
      current
    }
    val answer = JSObject()
    if (uri != null) answer.put("uri", uri)
    invoke.resolve(answer)
  }

  @Command
  fun refreshShortcuts(invoke: Invoke) {
    try {
      val args = invoke.parseArgs(RefreshShortcutsArgs::class.java)
      if (AppLanguage.remember(activity, args.language)) {
        // Channel names and descriptions follow the new language in the system settings.
        ReminderNotifier.ensureChannels(activity)
        AgentService.renameChannel(activity)
      }
      val count = synchronized(shortcutsLock) {
        shortcutsLabelled = true
        QuickEntry.publishShortcuts(
          activity,
          noteLabel = args.noteLabel,
          taskLabel = args.taskLabel,
          todayLabel = args.todayLabel,
          searchLabel = args.searchLabel
        )
      }
      invoke.resolve(JSObject().apply { put("count", count) })
    } catch (e: Exception) {
      invoke.reject("refreshShortcuts failed: ${e.message}", e)
    }
  }

  // ---------------------------------------------------------------------------------------------
  // App Lock, FLAG_SECURE, BiometricPrompt & Sensitive Clipboard
  // ---------------------------------------------------------------------------------------------

  @Command
  fun setSecureWindow(invoke: Invoke) {
    try {
      val args = invoke.parseArgs(SecureWindowArgs::class.java)
      AppLock.configuredSecure = args.secure
      AppLock.hideRecents = args.hideRecents
      activity.runOnUiThread { AppLock.apply(activity) }
      invoke.resolve()
    } catch (e: Exception) {
      invoke.reject("setSecureWindow failed: ${e.message}", e)
    }
  }

  @Command
  fun isDeviceSecure(invoke: Invoke) {
    invoke.resolve(granted(AppLock.deviceSecure(activity)))
  }

  @Command
  fun authenticateBiometric(invoke: Invoke) {
    try {
      val args = invoke.parseArgs(BiometricAuthArgs::class.java)
      activity.runOnUiThread {
        AppLock.authenticate(
          activity = activity,
          title = args.title.ifBlank { AppLanguage.localized(activity).getString(R.string.brulion_share_label) },
          subtitle = args.subtitle.orEmpty(),
          cancelText = args.cancelLabel ?: activity.getString(android.R.string.cancel)
        ) { ok, code, error ->
          val answer = JSObject()
          answer.put("ok", ok)
          if (!code.isNullOrEmpty()) answer.put("code", code)
          if (!error.isNullOrEmpty()) answer.put("error", error)
          invoke.resolve(answer)
        }
      }
    } catch (e: Exception) {
      invoke.reject("authenticateBiometric failed: ${e.message}", e)
    }
  }

  @Command
  fun copySensitiveClipboard(invoke: Invoke) {
    try {
      val args = invoke.parseArgs(SensitiveClipboardArgs::class.java)
      AppLock.copySensitive(activity, args.text)
      invoke.resolve()
    } catch (e: Exception) {
      invoke.reject("copySensitiveClipboard failed: ${e.message}", e)
    }
  }

  // ---------------------------------------------------------------------------------------------
  // Background Check Job & Agent Foreground Service
  // ---------------------------------------------------------------------------------------------

  @Command
  fun scheduleBackgroundCheck(invoke: Invoke) {
    try {
      val args = invoke.parseArgs(BackgroundCheckArgs::class.java)
      val status = BackgroundCheck.schedule(activity, args.enabled, args.intervalMinutes)
      val answer = JSObject()
      answer.put("scheduled", status.scheduled)
      status.lastRunAt?.let { answer.put("lastRunAt", it) }
      status.lastResult?.let { answer.put("lastResult", it) }
      invoke.resolve(answer)
    } catch (e: Exception) {
      invoke.reject("scheduleBackgroundCheck failed: ${e.message}", e)
    }
  }

  @Command
  fun runBackgroundCheckNow(invoke: Invoke) {
    worker.execute {
      try {
        val outcome = BackgroundCheck.runNow(activity)
        val answer = JSObject()
        answer.put("ok", outcome.ok)
        answer.put("ranAt", outcome.ranAt)
        answer.put("summary", outcome.summary)
        invoke.resolve(answer)
      } catch (e: Exception) {
        invoke.reject("runBackgroundCheckNow failed: ${e.message}", e)
      }
    }
  }

  @Command
  fun setAgentService(invoke: Invoke) {
    try {
      val args = invoke.parseArgs(AgentServiceArgs::class.java)
      val strings = AppLanguage.localized(activity)
      val work =
        AgentService.workFor(
          args,
          defaultTitle = strings.getString(R.string.brulion_agent_working),
          defaultStop = strings.getString(R.string.brulion_agent_stop)
        )
      AgentService.updateAsync(activity, work) { running, error ->
        if (error != null) {
          val msg = "setAgentService failed: ${error.message ?: error.javaClass.simpleName}"
          if (error is Exception) {
            invoke.reject(msg, error)
          } else {
            invoke.reject(msg)
          }
        } else {
          invoke.resolve(JSObject().apply { put("running", running) })
        }
      }
    } catch (e: Exception) {
      invoke.reject("setAgentService failed: ${e.message}", e)
    }
  }

  // ---------------------------------------------------------------------------------------------
  // Storage Access Framework (SAF) Tree Picker, Listing & Folder Sync
  // ---------------------------------------------------------------------------------------------

  @Command
  fun pickSafTree(invoke: Invoke) {
    try {
      val intent = Intent(Intent.ACTION_OPEN_DOCUMENT_TREE).apply {
        addFlags(
          Intent.FLAG_GRANT_READ_URI_PERMISSION or
            Intent.FLAG_GRANT_WRITE_URI_PERMISSION or
            Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION or
            Intent.FLAG_GRANT_PREFIX_URI_PERMISSION
        )
      }
      startActivityForResult(invoke, intent, "pickSafTreeResult")
    } catch (e: Exception) {
      invoke.reject("pickSafTree failed: ${e.message}", e)
    }
  }

  @ActivityCallback
  private fun pickSafTreeResult(invoke: Invoke, result: ActivityResult) {
    val treeUri = if (result.resultCode == Activity.RESULT_OK) result.data?.data else null
    if (treeUri == null) {
      invoke.resolve(JSObject().apply { put("cancelled", true) })
      return
    }
    try {
      val taken = JSONObject(TreeFolder.take(activity, treeUri.toString()))
      if (taken.has("error")) {
        invoke.reject("pickSafTree: ${taken.optString("message", taken.optString("error"))}")
        return
      }
      val answer = JSObject()
      answer.put("uri", taken.optString("uri", treeUri.toString()))
      answer.put("displayName", taken.optString("name", treeUri.lastPathSegment ?: ""))
      answer.put("cancelled", false)
      invoke.resolve(answer)
    } catch (e: Exception) {
      invoke.reject("pickSafTree failed: ${e.message}", e)
    }
  }

  @Command
  fun safListTree(invoke: Invoke) {
    val args = invoke.parseArgs(SafListTreeArgs::class.java)
    worker.execute {
      try {
        val json = Documents.list(activity, args.treeUri)
        invoke.resolve(JSObject().apply { put("json", json) })
      } catch (e: Exception) {
        invoke.reject("safListTree failed: ${e.message}", e)
      }
    }
  }

  @Command
  fun safSyncFolder(invoke: Invoke) {
    val args = invoke.parseArgs(SafSyncFolderArgs::class.java)
    worker.execute {
      try {
        val outcome = TreeFolder.syncFolder(activity, args.treeUri, args.localDir, args.direction ?: "both")
        val answer = JSObject()
        answer.put("copiedToLocal", outcome.copiedToLocal)
        answer.put("copiedToTree", outcome.copiedToTree)
        answer.put("deleted", outcome.deleted)
        answer.put("syncedAt", outcome.syncedAt)
        if (!outcome.error.isNullOrEmpty()) answer.put("error", outcome.error)
        invoke.resolve(answer)
      } catch (e: Exception) {
        invoke.reject("safSyncFolder failed: ${e.message}", e)
      }
    }
  }

  // ---------------------------------------------------------------------------------------------
  // Native Helpers: Ringtones, Open With, PDF Print, Camera, Audio Encode, Spell Check, Play Build
  // ---------------------------------------------------------------------------------------------

  @Command
  fun pickRingtone(invoke: Invoke) {
    try {
      val args = invoke.parseArgs(PickRingtoneArgs::class.java)
      val kind = SoundKind.fromKey(args.kind.trim().lowercase(Locale.ROOT)) ?: SoundKind.REMINDER
      if (args.reset) {
        ReminderSounds.reset(activity, kind)
        invoke.resolve(
          JSObject().apply {
            put("mode", SoundChoice.DEFAULT)
            put("uri", "")
            put("title", "")
            put("cancelled", false)
          }
        )
        return
      }
      pendingRingtoneKind = kind
      pluginPrefs().edit().putString(KEY_PENDING_RINGTONE_KIND, kind.key).apply()
      val current = SoundChoice.fromCurrentUri(args.currentUri, SoundStore(activity).channel(kind).choice)
      val intent = ReminderSounds.pickerIntent(activity, kind, current)
      startActivityForResult(invoke, intent, "pickRingtoneResult")
    } catch (e: Exception) {
      invoke.reject("pickRingtone failed: ${e.message}", e)
    }
  }

  @ActivityCallback
  private fun pickRingtoneResult(invoke: Invoke, result: ActivityResult) {
    val prefs = pluginPrefs()
    val kind = SoundKind.fromKey(prefs.getString(KEY_PENDING_RINGTONE_KIND, null)) ?: pendingRingtoneKind
    prefs.edit().remove(KEY_PENDING_RINGTONE_KIND).apply()
    if (result.resultCode != Activity.RESULT_OK) {
      invoke.resolve(
        JSObject().apply {
          put("mode", SoundChoice.DEFAULT)
          put("uri", "")
          put("title", "")
          put("cancelled", true)
        }
      )
      return
    }
    try {
      val choice = ReminderSounds.picked(activity, kind, result.data)
      ReminderSounds.applyOne(activity, kind, choice)
      val answer = JSObject()
      answer.put("mode", choice.mode)
      answer.put("uri", choice.uri)
      answer.put("title", choice.title)
      answer.put("cancelled", false)
      invoke.resolve(answer)
    } catch (e: Exception) {
      invoke.reject("pickRingtone failed: ${e.message}", e)
    }
  }

  @Command
  fun openWithFile(invoke: Invoke) {
    try {
      val args = invoke.parseArgs(OpenWithFileArgs::class.java)
      val code = OpenWith.view(activity, args.path, args.mime ?: "*/*")
      invoke.resolve(JSObject().apply { put("status", OpenWith.statusName(code)) })
    } catch (e: Exception) {
      invoke.reject("openWithFile failed: ${e.message}", e)
    }
  }

  /**
   * Rust-only command invoked from `src-tauri/src/image_actions.rs` (`vault_copy_image`) after
   * active-vault jail validation; intentionally omitted from `permissions/default.toml` so WebView
   * cannot pass arbitrary paths. `MediaShare` enforces defense-in-depth path and MIME checks too.
   */
  @Command
  fun copyImageClipboard(invoke: Invoke) {
    try {
      val args = invoke.parseArgs(CopyImageClipboardArgs::class.java)
      if (args.path.isBlank() || args.path.contains('\u0000')) {
        invoke.resolve(
          JSObject().apply {
            put("ok", false)
            put("status", MediaShare.STATUS_FAILED)
            put("error", "Invalid image path")
          },
        )
        return
      }
      worker.execute {
        try {
          val prepared = MediaShare.prepareForClipboard(activity, args.path, args.mime)
          if (prepared == null) {
            invoke.resolve(
              JSObject().apply {
                put("ok", false)
                put("status", MediaShare.STATUS_FAILED)
                put("error", "Cannot prepare image for clipboard")
              },
            )
            return@execute
          }
          activity.runOnUiThread {
            try {
              val copied = MediaShare.setClipboardUri(activity, prepared, args.label)
              val answer = JSObject().apply {
                put("ok", copied)
                put("status", if (copied) MediaShare.STATUS_COPIED else MediaShare.STATUS_FAILED)
                if (!copied) put("error", "Clipboard manager rejected the image")
              }
              invoke.resolve(answer)
            } catch (e: Exception) {
              invoke.reject("copyImageClipboard failed: ${e.message}", e)
            }
          }
        } catch (e: Exception) {
          invoke.reject("copyImageClipboard failed: ${e.message}", e)
        }
      }
    } catch (e: Exception) {
      invoke.reject("copyImageClipboard failed: ${e.message}", e)
    }
  }

  /**
   * Rust-only command invoked from `src-tauri/src/image_actions.rs` (`vault_share_image`) after
   * active-vault jail validation; intentionally omitted from `permissions/default.toml`.
   */
  @Command
  fun shareFile(invoke: Invoke) {
    try {
      val args = invoke.parseArgs(ShareFileArgs::class.java)
      if (args.path.isBlank() || args.path.contains('\u0000')) {
        invoke.resolve(JSObject().apply { put("status", MediaShare.STATUS_FAILED) })
        return
      }
      worker.execute {
        try {
          val prepared = MediaShare.prepareForShare(activity, args.path, args.mime)
          if (prepared == null) {
            invoke.resolve(JSObject().apply { put("status", MediaShare.STATUS_FAILED) })
            return@execute
          }
          activity.runOnUiThread {
            try {
              val status = MediaShare.launchShareSheet(activity, prepared, args.title, args.chooserTitle)
              invoke.resolve(JSObject().apply { put("status", status) })
            } catch (e: Exception) {
              invoke.reject("shareFile failed: ${e.message}", e)
            }
          }
        } catch (e: Exception) {
          invoke.reject("shareFile failed: ${e.message}", e)
        }
      }
    } catch (e: Exception) {
      invoke.reject("shareFile failed: ${e.message}", e)
    }
  }

  @Command
  fun printPdf(invoke: Invoke) {
    try {
      val args = invoke.parseArgs(PrintPdfArgs::class.java)
      val file = File(args.path)
      val jobName = args.jobName?.takeIf { it.isNotBlank() } ?: file.nameWithoutExtension.ifBlank { "Brulion" }
      activity.runOnUiThread {
        try {
          val started = PdfPrint.print(activity, file, jobName)
          invoke.resolve(JSObject().apply { put("started", started) })
        } catch (e: Throwable) {
          val msg = "printPdf failed: ${e.message}"
          if (e is Exception) {
            invoke.reject(msg, e)
          } else {
            invoke.reject(msg)
          }
        }
      }
    } catch (e: Exception) {
      invoke.reject("printPdf failed: ${e.message}", e)
    }
  }

  @Command
  fun captureCameraPhoto(invoke: Invoke) {
    var createdFile: File? = null
    try {
      val args = invoke.parseArgs(CaptureCameraPhotoArgs::class.java)
      val fileName = "brulion-${System.currentTimeMillis()}-${UUID.randomUUID().toString().take(8)}.jpg"
      val authority = activity.packageName + ".brulionprovider"
      val requestedDir = if (args.destDir.isNotBlank()) File(args.destDir) else File(activity.cacheDir, "camera")
      requestedDir.mkdirs()
      var photoFile = File(requestedDir, fileName)
      val uri = try {
        FileProvider.getUriForFile(activity, authority, photoFile)
      } catch (_: IllegalArgumentException) {
        // Requested dir (e.g. removable SD storage) is outside FileProvider roots; fall back to cacheDir.
        val fallbackDir = File(activity.cacheDir, "camera")
        fallbackDir.mkdirs()
        photoFile = File(fallbackDir, fileName)
        FileProvider.getUriForFile(activity, authority, photoFile)
      }
      createdFile = photoFile
      val prefs = pluginPrefs()
      val now = System.currentTimeMillis()
      val expired = CameraPhotos.parse(prefs.getString(KEY_CAMERA_PHOTOS, null)).expire(now)
      expired.gone.forEach { File(it).delete() }
      val began = expired.photos.begin(
        PhotoRecord(
          file = photoFile.absolutePath,
          notebook = args.destDir.trim(),
          purpose = "capture",
          started = now
        )
      )
      began.gone.forEach { File(it).delete() }
      prefs.edit().putString(KEY_CAMERA_PHOTOS, began.photos.toJson()).apply()
      pendingCameraFile = photoFile
      val intent = Intent(MediaStore.ACTION_IMAGE_CAPTURE).apply {
        putExtra(MediaStore.EXTRA_OUTPUT, uri)
        addFlags(Intent.FLAG_GRANT_WRITE_URI_PERMISSION or Intent.FLAG_GRANT_READ_URI_PERMISSION)
      }
      startActivityForResult(invoke, intent, "captureCameraPhotoResult")
    } catch (e: Exception) {
      pendingCameraFile = null
      createdFile?.delete()
      val prefs = pluginPrefs()
      val cleared = CameraPhotos.parse(prefs.getString(KEY_CAMERA_PHOTOS, null)).answer(false) { 0L }
      prefs.edit().putString(KEY_CAMERA_PHOTOS, cleared.photos.toJson()).apply()
      invoke.reject("captureCameraPhoto failed: ${e.message}", e)
    }
  }

  @ActivityCallback
  private fun captureCameraPhotoResult(invoke: Invoke, result: ActivityResult) {
    val prefs = pluginPrefs()
    val stored = CameraPhotos.parse(prefs.getString(KEY_CAMERA_PHOTOS, null))
    val file = pendingCameraFile ?: stored.pending?.file?.let { File(it) }
    val requestedDestDir = stored.pending?.notebook.orEmpty()
    pendingCameraFile = null
    val ok = result.resultCode == Activity.RESULT_OK && file != null
    val answered = stored.answer(ok) { path -> File(path).takeIf { it.isFile }?.length() ?: 0L }
    // Handed straight back to JS below: remove from `taken` so expire() never deletes delivered photos later.
    val deliveredPath = answered.kept?.file
    val persisted = if (deliveredPath != null) {
      answered.photos.copy(taken = answered.photos.taken.filter { it.file != deliveredPath })
    } else {
      answered.photos
    }
    prefs.edit().putString(KEY_CAMERA_PHOTOS, persisted.toJson()).apply()
    answered.gone.forEach { File(it).delete() }
    if (file == null || !ok || !file.isFile || file.length() <= 0L) {
      file?.delete()
      invoke.resolve(JSObject().apply { put("cancelled", true) })
      return
    }
    val finalFile = moveFallbackCameraPhotoIfNeeded(file, requestedDestDir)
    val answer = JSObject()
    answer.put("path", finalFile.absolutePath)
    answer.put("cancelled", false)
    invoke.resolve(answer)
  }

  private fun moveFallbackCameraPhotoIfNeeded(file: File, destDir: String): File {
    if (destDir.isBlank()) return file
    val targetDir = File(destDir)
    val alreadyInDest = try {
      file.canonicalFile.parentFile == targetDir.canonicalFile
    } catch (_: Exception) {
      false
    }
    if (alreadyInDest) return file
    return try {
      if (!targetDir.isDirectory && !targetDir.mkdirs()) return file
      val moved = File(targetDir, file.name)
      if (file.renameTo(moved)) {
        moved
      } else {
        file.inputStream().use { inp -> moved.outputStream().use { out -> inp.copyTo(out) } }
        if (moved.isFile && moved.length() > 0L) {
          file.delete()
          moved
        } else {
          moved.delete()
          file
        }
      }
    } catch (e: Exception) {
      Log.w(TAG, "could not move fallback camera photo to $destDir; keeping ${file.absolutePath}", e)
      file
    }
  }

  @Command
  fun encodeWavToM4a(invoke: Invoke) {
    val args = invoke.parseArgs(EncodeWavToM4aArgs::class.java)
    worker.execute {
      try {
        val err = AudioEncoder.wavToM4a(args.wavPath, args.m4aPath)
        val answer = JSObject()
        answer.put("ok", err.isEmpty())
        if (err.isNotEmpty()) answer.put("error", err)
        invoke.resolve(answer)
      } catch (e: Exception) {
        invoke.reject("encodeWavToM4a failed: ${e.message}", e)
      }
    }
  }

  @Command
  fun nativeSpellCheck(invoke: Invoke) {
    val args = invoke.parseArgs(NativeSpellCheckArgs::class.java)
    worker.execute {
      try {
        val json = SpellCheck.checkText(activity, args.language, args.text)
        invoke.resolve(JSObject().apply { put("suggestionsJson", json) })
      } catch (e: Exception) {
        invoke.reject("nativeSpellCheck failed: ${e.message}", e)
      }
    }
  }

  @Command
  @Suppress("DEPRECATION")
  fun isPlayBuild(invoke: Invoke) {
    val play = try {
      val info = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
        activity.packageManager.getPackageInfo(
          activity.packageName,
          PackageManager.PackageInfoFlags.of(PackageManager.GET_PERMISSIONS.toLong())
        )
      } else {
        activity.packageManager.getPackageInfo(activity.packageName, PackageManager.GET_PERMISSIONS)
      }
      val perms = info.requestedPermissions?.toSet() ?: emptySet()
      Manifest.permission.MANAGE_EXTERNAL_STORAGE !in perms
    } catch (_: Exception) {
      false
    }
    invoke.resolve(granted(play))
  }

  // ---------------------------------------------------------------------------------------------
  // Event delivery & helpers
  // ---------------------------------------------------------------------------------------------

  private fun activationFrom(intent: Intent?): JSObject? {
    if (intent == null || !intent.hasExtra(Extras.PATH)) return null
    val path = intent.getStringExtra(Extras.PATH)
    val line = intent.getIntExtra(Extras.LINE, 0)
    val notificationId = if (intent.hasExtra(Extras.NOTIFICATION_ID)) intent.getIntExtra(Extras.NOTIFICATION_ID, 0) else null
    val notificationTag = intent.getStringExtra(Extras.NOTIFICATION_TAG)
    intent.removeExtra(Extras.PATH)
    intent.removeExtra(Extras.LINE)
    intent.removeExtra(Extras.NOTIFICATION_ID)
    intent.removeExtra(Extras.NOTIFICATION_TAG)
    if ((intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) != 0) return null
    if (notificationId != null) {
      // The tapped notification goes away without the UI thread waiting on NotificationManager.
      OffMainThread.run(
        worker,
        listOf(
          OffMainThread.Task("cancel notification") {
            if (!notificationTag.isNullOrEmpty()) {
              NotificationManagerCompat.from(activity).cancel(notificationTag, notificationId)
            } else {
              ReminderNotifier.cancel(activity, notificationId)
            }
          }
        ),
        this::logOffMainThreadFailure
      )
    }
    if (path == null) return null
    val activation = JSObject()
    activation.put("path", path)
    activation.put("line", line)
    return activation
  }

  private fun deliver(activation: JSObject) {
    synchronized(pluginLock) { pendingActivation = activation }
    flushPendingBridgeQueues()
  }

  private fun granted(value: Boolean): JSObject = JSObject().apply { put("granted", value) }

  private fun packageUri(): Uri = Uri.parse("package:" + activity.packageName)

  private fun appDetailsIntent(): Intent = Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, packageUri())

  @RequiresApi(Build.VERSION_CODES.O)
  private fun notificationSettingsIntent(): Intent =
    Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, activity.packageName)

  private fun startFirst(vararg intents: Intent): Boolean {
    for (intent in intents) {
      try {
        activity.startActivity(intent)
        return true
      } catch (_: ActivityNotFoundException) {
        Log.w(TAG, "no activity for ${intent.action}")
      } catch (e: SecurityException) {
        Log.w(TAG, "not allowed to open ${intent.action}", e)
      }
    }
    return false
  }

  internal class AutomationJsBridge(private val registry: AutomationCallRegistry) {
    @JavascriptInterface
    fun reportResult(token: String?, resultJson: String?) {
      if (token.isNullOrBlank()) return
      registry.onReportResult(token, resultJson.orEmpty())
    }
  }

  internal class AutomationCallRegistry(private val scheduler: ScheduledExecutorService) {
    private class PendingCall(
      val onDone: (AutomationReceiver.LiveDispatchState, JSONObject?) -> Unit,
    ) {
      val done = AtomicBoolean(false)
      @Volatile var future: ScheduledFuture<*>? = null

      fun cancelFuture() {
        future?.cancel(false)
      }

      fun complete(state: AutomationReceiver.LiveDispatchState, result: JSONObject?) {
        if (done.compareAndSet(false, true)) {
          onDone(state, result)
        }
      }
    }

    private val pending = ConcurrentHashMap<String, PendingCall>()

    fun begin(
      timeoutMs: Long,
      onDone: (AutomationReceiver.LiveDispatchState, JSONObject?) -> Unit,
    ): String {
      val token = UUID.randomUUID().toString()
      val call = PendingCall(onDone)
      pending[token] = call
      val scheduled = try {
        scheduler.schedule(
          {
            val expired = pending.remove(token) ?: return@schedule
            expired.complete(
              AutomationReceiver.LiveDispatchState.DISPATCHED,
              JSONObject().put("ok", false).put("error", "timeout"),
            )
          },
          timeoutMs,
          TimeUnit.MILLISECONDS,
        )
      } catch (_: RejectedExecutionException) {
        null
      }
      call.future = scheduled
      if (call.done.get()) {
        scheduled?.cancel(false)
      }
      return token
    }

    fun onEvaluateResult(token: String, rawResult: String?) {
      if (rawResult?.trim() == "\"dispatched\"") return
      failUnavailable(token)
    }

    fun onReportResult(token: String, resultJson: String) {
      val call = pending.remove(token) ?: return
      call.cancelFuture()
      val parsed = try {
        JSONObject(resultJson)
      } catch (_: JSONException) {
        JSONObject().put("ok", false).put("error", "bad_result")
      }
      call.complete(AutomationReceiver.LiveDispatchState.DISPATCHED, parsed)
    }

    fun failUnavailable(token: String) {
      val call = pending.remove(token) ?: return
      call.cancelFuture()
      call.complete(AutomationReceiver.LiveDispatchState.UNAVAILABLE, null)
    }

    fun drainUnavailable() {
      for (token in pending.keys.toList()) {
        failUnavailable(token)
      }
    }

    companion object {
      private fun quoteJsString(value: String): String =
        JSONObject.quote(value)
          .replace("\u2028", "\\u2028")
          .replace("\u2029", "\\u2029")

      fun buildDispatchScript(uri: String, token: String): String {
        val quotedUri = quoteJsString(uri)
        val quotedToken = quoteJsString(token)
        return "(function(u,tok){try{var fn=window.__BRULION_RUN_AUTOMATION_URI__;" +
          "if(typeof fn!=='function')return 'unavailable';" +
          "Promise.resolve(fn(u,true)).then(function(res){" +
          "if(window.$JS_AUTOMATION_INTERFACE){" +
          "window.$JS_AUTOMATION_INTERFACE.reportResult(tok,JSON.stringify(res||{ok:false,error:'failed'}));" +
          "}},function(err){" +
          "if(window.$JS_AUTOMATION_INTERFACE){" +
          "window.$JS_AUTOMATION_INTERFACE.reportResult(tok,JSON.stringify({ok:false,error:'failed',message:String(err)}));" +
          "}});return 'dispatched';}catch(e){return 'unavailable';}})($quotedUri,$quotedToken)"
      }
    }
  }

  companion object {
    private val pluginLock = Any()
    private var activePlugin: BrulionAndroidPlugin? = null
    private var pendingShareJson: String? = null
    private var pendingAutomationUri: String? = null
    private val automationTimer: ScheduledExecutorService =
      Executors.newSingleThreadScheduledExecutor { runnable ->
        Thread(runnable, "brulion-automation-timeout").apply { isDaemon = true }
      }
    private val automationCalls = AutomationCallRegistry(automationTimer)

    internal fun isAttached(): Boolean = synchronized(pluginLock) { activePlugin != null }

    internal fun dispatchAutomationUriForResult(
      uri: String,
      timeoutMs: Long = AutomationReceiver.LIVE_RESULT_TIMEOUT_MS,
      onDone: (AutomationReceiver.LiveDispatchState, JSONObject?) -> Unit,
    ) {
      val (plugin, webView) = synchronized(pluginLock) {
        val p = activePlugin
        p to p?.hostWebView
      }
      if (plugin == null || webView == null) {
        onDone(AutomationReceiver.LiveDispatchState.UNAVAILABLE, null)
        return
      }
      val token = automationCalls.begin(timeoutMs, onDone)
      val script = AutomationCallRegistry.buildDispatchScript(uri, token)
      val eval = Runnable {
        val stillAttached = synchronized(pluginLock) {
          activePlugin === plugin && plugin.hostWebView === webView
        }
        if (!stillAttached) {
          automationCalls.failUnavailable(token)
          return@Runnable
        }
        try {
          webView.evaluateJavascript(script) { rawResult ->
            automationCalls.onEvaluateResult(token, rawResult)
          }
        } catch (e: RuntimeException) {
          Log.w(TAG, "failed to dispatch automation URI to WebView", e)
          automationCalls.failUnavailable(token)
        }
      }
      if (Looper.myLooper() == Looper.getMainLooper()) {
        eval.run()
      } else {
        plugin.activity.runOnUiThread(eval)
      }
    }

    internal fun deliverShare(json: String) {
      synchronized(pluginLock) {
        pendingShareJson = json
        activePlugin
      }?.flushPendingBridgeQueues()
    }

    internal fun deliverAutomationUri(uri: String) {
      synchronized(pluginLock) {
        pendingAutomationUri = uri
        activePlugin
      }?.flushPendingBridgeQueues()
    }

    internal fun notifyWidgetInboxUpdated() {
      synchronized(pluginLock) { activePlugin }?.pageEvents?.send(EVENT_WIDGET_INBOX, JSObject())
    }

    /** Hands the agent notification's Stop to the app; false when no page listens for it. */
    internal fun notifyAgentStopRequested(): Boolean =
      synchronized(pluginLock) { activePlugin }?.pageEvents?.send(EVENT_AGENT_STOP, JSObject()) == true
  }
}
