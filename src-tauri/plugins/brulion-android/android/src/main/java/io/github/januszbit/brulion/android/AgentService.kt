// Brulion — offline-first Markdown notes. SPDX-License-Identifier: AGPL-3.0-or-later

package io.github.januszbit.brulion.android

import android.annotation.SuppressLint
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.PowerManager
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat

/**
 * Foreground service (`dataSync`) that keeps active AI / remote agent sessions alive while the
 * screen is off or Brulion is backgrounded, holding a timed partial wake lock and showing a quiet
 * ongoing notification.
 */
class AgentService : Service() {
  private var wakeLock: PowerManager.WakeLock? = null
  private val renew = Runnable { renewWakeLock() }

  override fun onBind(intent: Intent?): IBinder? = null

  override fun onCreate() {
    super.onCreate()
    instance = this
  }

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    if (!goForeground()) {
      stopNow()
      return START_NOT_STICKY
    }
    apply()
    return START_NOT_STICKY
  }

  override fun onTimeout(startId: Int, fgsType: Int) {
    Log.i(TAG, "foreground service timeout reached; stopping AgentService")
    timedOut = true
    stopNow()
  }

  override fun onDestroy() {
    handler.removeCallbacks(renew)
    wakeLock?.let { if (it.isHeld) it.release() }
    wakeLock = null
    if (instance === this) instance = null
    started = false
    super.onDestroy()
  }

  private fun goForeground(): Boolean {
    val work = current ?: Work("", "", "", true)
    return try {
      val notification = notification(this, work)
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
        startForeground(NOTIFICATION_ID, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
      } else {
        startForeground(NOTIFICATION_ID, notification)
      }
      true
    } catch (e: RuntimeException) {
      Log.w(TAG, "the agent foreground service did not start", e)
      false
    }
  }

  @SuppressLint("MissingPermission")
  private fun apply() {
    val work = current
    if (work == null) {
      stopNow()
      return
    }
    try {
      NotificationManagerCompat.from(this).notify(NOTIFICATION_ID, notification(this, work))
    } catch (e: RuntimeException) {
      Log.w(TAG, "the agent notification was not updated", e)
    }
    if (work.waiting) {
      handler.removeCallbacks(renew)
      wakeLock?.let { if (it.isHeld) it.release() }
    } else {
      renewWakeLock()
    }
  }

  private fun renewWakeLock() {
    val lock =
      wakeLock
        ?: (getSystemService(Context.POWER_SERVICE) as? PowerManager)
          ?.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "Brulion:agent")
          ?.also {
            it.setReferenceCounted(false)
            wakeLock = it
          }
        ?: return
    lock.acquire(WAKE_LOCK_MS)
    handler.removeCallbacks(renew)
    handler.postDelayed(renew, WAKE_RENEW_MS)
  }

  private fun stopNow() {
    handler.removeCallbacks(renew)
    wakeLock?.let { if (it.isHeld) it.release() }
    stopForeground(STOP_FOREGROUND_REMOVE)
    stopSelf()
  }

  internal data class Work(
    val title: String,
    val text: String,
    val stop: String,
    val waiting: Boolean,
    val progress: Int = -1,
    val kind: String = "agent"
  )

  internal enum class Step { START, APPLY, STOP_LATER, NOTHING }

  companion object {
    private const val TAG = "BrulionAgent"
    const val CHANNEL_AGENTS = "agents"
    const val NOTIFICATION_ID = -0x4220
    internal const val ACTION_STOP = "io.github.januszbit.brulion.action.AGENT_STOP"
    private const val STOP_DELAY_MS = 3000L
    private const val WAKE_LOCK_MS = 15L * 60 * 1000
    private const val WAKE_RENEW_MS = 10L * 60 * 1000

    private val handler by lazy { Handler(Looper.getMainLooper()) }

    @Volatile private var instance: AgentService? = null
    @Volatile private var started = false
    @Volatile private var timedOut = false
    @Volatile private var current: Work? = null
    private val stopLater = Runnable { instance?.apply() }

    /**
     * True while the foreground service is actively running or starting for current work.
     * Returns false immediately once a stop has been requested (even while [stopLater] drains).
     */
    fun isRunning(): Boolean = (instance != null || started) && current != null

    fun update(
      context: Context,
      title: String,
      text: String,
      stop: String,
      waiting: Boolean,
      progress: Int = -1,
      kind: String = "agent"
    ): Boolean {
      var active = title.isNotEmpty()
      updateAsync(context, title, text, stop, waiting, progress, kind) { running, error ->
        active = running && error == null
      }
      return active
    }

    fun updateAsync(
      context: Context,
      title: String,
      text: String,
      stop: String,
      waiting: Boolean,
      progress: Int = -1,
      kind: String = "agent",
      onDone: (running: Boolean, error: Throwable?) -> Unit
    ) {
      val app = context.applicationContext
      val work = if (title.isEmpty()) null else Work(title, text, stop, waiting, progress, kind)
      val applyState = Runnable {
        handler.removeCallbacks(stopLater)
        val step = next(work != null, current != null, instance != null, started, timedOut)
        current = work
        if (work == null) timedOut = false
        var error: Throwable? = null
        when (step) {
          Step.STOP_LATER -> handler.postDelayed(stopLater, STOP_DELAY_MS)
          Step.APPLY -> instance?.apply()
          Step.START -> {
            error = start(app)
            if (error != null) {
              current = null
            }
          }
          Step.NOTHING -> Unit
        }
        onDone(isRunning(), error)
      }
      if (Looper.myLooper() == Looper.getMainLooper()) {
        applyState.run()
      } else {
        handler.post(applyState)
      }
    }

    internal fun next(working: Boolean, wasWorking: Boolean, running: Boolean, starting: Boolean, timedOut: Boolean): Step =
      when {
        !working -> Step.STOP_LATER
        running -> Step.APPLY
        starting -> Step.NOTHING
        timedOut && wasWorking -> Step.NOTHING
        else -> Step.START
      }

    @SuppressLint("InlinedApi")
    internal fun typeFor(kind: String, sdk: Int): Int =
      if (sdk >= Build.VERSION_CODES.Q) {
        ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC
      } else {
        0
      }

    internal fun stopRequested() {
      handler.removeCallbacks(stopLater)
      current = null
      instance?.stopNow()
    }

    private fun start(context: Context): Throwable? {
      ensureChannel(context)
      return try {
        ContextCompat.startForegroundService(context, Intent(context, AgentService::class.java))
        started = true
        timedOut = false
        null
      } catch (e: RuntimeException) {
        started = false
        Log.w(TAG, "the agent foreground service could not be started", e)
        e
      }
    }

    fun ensureChannel(context: Context) {
      if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
      val manager = context.getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager ?: return
      val channel =
        NotificationChannel(
          CHANNEL_AGENTS,
          context.getString(R.string.brulion_channel_agents),
          NotificationManager.IMPORTANCE_LOW
        )
      channel.description = context.getString(R.string.brulion_channel_agents_description)
      channel.setShowBadge(false)
      manager.createNotificationChannel(channel)
    }

    internal fun notification(context: Context, work: Work): Notification {
      ensureChannel(context)
      val builder =
        NotificationCompat.Builder(context, CHANNEL_AGENTS)
          .setSmallIcon(R.drawable.ic_stat_brulion)
          .setContentTitle(work.title.ifEmpty { context.getString(R.string.brulion_agent_working) })
          .setOngoing(true)
          .setOnlyAlertOnce(true)
          .setSilent(true)
          .setShowWhen(false)
          .setCategory(NotificationCompat.CATEGORY_PROGRESS)
          .setPriority(NotificationCompat.PRIORITY_LOW)
          .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
          .setForegroundServiceBehavior(NotificationCompat.FOREGROUND_SERVICE_DEFERRED)
      if (work.text.isNotEmpty()) builder.setContentText(work.text)
      if (work.progress >= 0) {
        builder.setProgress(100, work.progress.coerceIn(0, 100), false)
      } else if (!work.waiting) {
        builder.setProgress(0, 0, true)
      }
      context.packageManager.getLaunchIntentForPackage(context.packageName)?.let { launch ->
        launch.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
        builder.setContentIntent(
          PendingIntent.getActivity(context, NOTIFICATION_ID, launch, PendingIntent.FLAG_IMMUTABLE)
        )
      }
      if (work.stop.isNotEmpty()) {
        val stop = Intent(context, AgentStopReceiver::class.java).setAction(ACTION_STOP)
        builder.addAction(
          0,
          work.stop,
          PendingIntent.getBroadcast(
            context,
            NOTIFICATION_ID,
            stop,
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
          )
        )
      }
      return builder.build()
    }
  }
}

class AgentStopReceiver : BroadcastReceiver() {
  override fun onReceive(context: Context, intent: Intent) {
    if (intent.action == AgentService.ACTION_STOP) AgentService.stopRequested()
  }
}
