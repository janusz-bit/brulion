// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

package io.github.januszbit.brulion.android

import android.animation.ValueAnimator
import android.app.Activity
import android.app.KeyguardManager
import android.content.Context
import android.content.Intent
import android.content.res.Configuration
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.text.TextUtils
import android.text.format.DateFormat
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import android.view.accessibility.AccessibilityManager
import android.widget.Button
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import androidx.core.content.ContextCompat
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import java.util.Date

/**
 * Full-screen alarm shown over the lock screen when an alarm rings while the screen is off.
 * Styled with Nocny 2 / Papier 2 (`brulion_*` colors), slide-to-snooze/dismiss [AlarmSlider],
 * and an automatic two-button fallback when TalkBack / touch exploration or reduced motion is on.
 */
class AlarmActivity : Activity() {
  private val handler = Handler(Looper.getMainLooper())
  private var reminder: Reminder? = null
  private var handled = false

  /** How long "Snooze" sleeps: the app's setting when the alarm was shown, as its label says. */
  private var snoozeMinutes = ReminderSettings.DEFAULT_SNOOZE_MINUTES

  private val stopRinging = Runnable {
    if (!handled) {
      reminder?.let { RingTimeout.expire(this, it) }
      finish()
    }
  }

  private val onAlarmStopped: (Int) -> Unit = { id ->
    if (!handled && id == reminder?.id) finish()
  }

  /** The alarm screen speaks the app's language, not only the phone's ([AppLanguage]). */
  override fun attachBaseContext(newBase: Context) {
    super.attachBaseContext(AppLanguage.localized(newBase))
  }

  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    showOverLockScreen()
    configureSystemBars()
    RingTimeout.addListener(onAlarmStopped)
    if (!bind(intent)) finish()
  }

  override fun onNewIntent(intent: Intent) {
    super.onNewIntent(intent)
    setIntent(intent)
    bind(intent)
  }

  override fun onResume() {
    super.onResume()
    val shown = reminder ?: return
    if (!handled && !ReminderNotifier.isRinging(this, shown.id)) finish()
  }

  override fun onDestroy() {
    handler.removeCallbacks(stopRinging)
    RingTimeout.removeListener(onAlarmStopped)
    super.onDestroy()
  }

  private fun showOverLockScreen() {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O_MR1) {
      setShowWhenLocked(true)
      setTurnScreenOn(true)
    } else {
      @Suppress("DEPRECATION")
      window.addFlags(
        WindowManager.LayoutParams.FLAG_SHOW_WHEN_LOCKED or WindowManager.LayoutParams.FLAG_TURN_SCREEN_ON
      )
    }
    window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
  }

  private fun configureSystemBars() {
    val night = (resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK) == Configuration.UI_MODE_NIGHT_YES
    val controller = WindowCompat.getInsetsController(window, window.decorView)
    controller.isAppearanceLightStatusBars = !night
    controller.isAppearanceLightNavigationBars = !night
  }

  private fun bind(intent: Intent?): Boolean {
    val reminder = Reminder.fromIntent(intent) ?: return false
    this.reminder = reminder
    handled = false
    snoozeMinutes = ReminderSettingsStore.load(this).snoozeMinutes
    val root = content(reminder)
    setContentView(root)
    ViewCompat.requestApplyInsets(root)
    handler.removeCallbacks(stopRinging)
    val stopAt = intent?.getLongExtra(Extras.STOP_AT, 0L) ?: 0L
    if (stopAt > 0L) {
      handler.postDelayed(stopRinging, (stopAt - SystemClock.elapsedRealtime()).coerceAtLeast(0L))
    }
    return true
  }

  private fun dp(value: Int): Int =
    TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, value.toFloat(), resources.displayMetrics).toInt()

  private fun color(res: Int): Int = ContextCompat.getColor(this, res)

  private fun useButtonFallback(): Boolean {
    val a11y = getSystemService(Context.ACCESSIBILITY_SERVICE) as? AccessibilityManager
    val touchExploration = a11y?.isTouchExplorationEnabled == true
    val animationsOff = Build.VERSION.SDK_INT >= Build.VERSION_CODES.O && !ValueAnimator.areAnimatorsEnabled()
    return touchExploration || animationsOff
  }

  private fun content(reminder: Reminder): View {
    val scroll = ScrollView(this).apply {
      isFillViewport = true
      isVerticalScrollBarEnabled = false
      setBackgroundColor(color(R.color.brulion_ground))
    }
    val root = LinearLayout(this)
    root.orientation = LinearLayout.VERTICAL
    root.gravity = Gravity.CENTER_HORIZONTAL
    val baseLeft = dp(32)
    val baseTop = dp(56)
    val baseRight = dp(32)
    val baseBottom = dp(40)
    root.setPadding(baseLeft, baseTop, baseRight, baseBottom)
    ViewCompat.setOnApplyWindowInsetsListener(scroll) { _, insets ->
      val bars = insets.getInsets(WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout())
      root.setPadding(
        baseLeft + bars.left,
        baseTop + bars.top,
        baseRight + bars.right,
        baseBottom + bars.bottom
      )
      insets
    }
    root.setBackgroundColor(color(R.color.brulion_ground))

    // 1. Amber "Alarm" capsule chip
    val chip = TextView(this)
    chip.text = getString(R.string.brulion_alarm_heading)
    chip.setTextColor(color(R.color.brulion_amber))
    chip.setTextSize(TypedValue.COMPLEX_UNIT_SP, 13f)
    chip.setPadding(dp(14), dp(6), dp(14), dp(6))
    chip.background = GradientDrawable().apply {
      cornerRadius = dp(999).toFloat()
      setColor(color(R.color.brulion_amber_bg))
    }
    root.addView(chip, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT))

    // 2. Monospace clock readout (56 sp)
    val clock = TextView(this)
    clock.text = DateFormat.getTimeFormat(this).format(Date(reminder.at))
    clock.typeface = Typeface.MONOSPACE
    clock.setTextColor(color(R.color.brulion_ink))
    clock.setTextSize(TypedValue.COMPLEX_UNIT_SP, 56f)
    clock.gravity = Gravity.CENTER
    root.addView(clock, wrap(topMargin = dp(20)))

    // 3. Serif title (28 sp bold, max 3 lines) — redacted when App Lock is engaged
    val (displayTitle, displayBody) =
      ReminderRedaction.alarmScreenCopy(
        reminder = reminder,
        locked = ReminderRedaction.isLocked(this),
        defaultTitle = getString(R.string.brulion_reminder_default_title),
        lockedAlarmText = getString(R.string.brulion_alarm_locked)
      )
    val title = TextView(this)
    title.text = displayTitle
    title.typeface = Typeface.create(Typeface.SERIF, Typeface.BOLD)
    title.setTextColor(color(R.color.brulion_ink))
    title.setTextSize(TypedValue.COMPLEX_UNIT_SP, 28f)
    title.gravity = Gravity.CENTER
    title.maxLines = 3
    title.ellipsize = TextUtils.TruncateAt.END
    root.addView(title, wrap(topMargin = dp(16)))

    // 4. Body (16 sp muted, max 4 lines)
    if (displayBody.isNotBlank()) {
      val body = TextView(this)
      body.text = displayBody
      body.setTextColor(color(R.color.brulion_ink_muted))
      body.setTextSize(TypedValue.COMPLEX_UNIT_SP, 16f)
      body.gravity = Gravity.CENTER
      body.maxLines = 4
      body.ellipsize = TextUtils.TruncateAt.END
      root.addView(body, wrap(topMargin = dp(10)))
    }

    // 5. Flexible spacer
    root.addView(View(this), LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))

    // 6. Slider (or accessible 2-button fallback when TalkBack / reduced motion is active)
    if (useButtonFallback()) {
      val row = LinearLayout(this)
      row.orientation = LinearLayout.HORIZONTAL
      val snooze = Button(this, null, android.R.attr.borderlessButtonStyle).apply {
        text = getString(R.string.brulion_action_snooze, snoozeMinutes)
        isAllCaps = false
        setTextColor(color(R.color.brulion_amber))
        setTextSize(TypedValue.COMPLEX_UNIT_SP, 15f)
        background = GradientDrawable().apply {
          cornerRadius = dp(12).toFloat()
          setColor(color(R.color.brulion_amber_bg))
          setStroke(dp(1), color(R.color.brulion_amber))
        }
        setOnClickListener { snooze(reminder) }
      }
      val dismiss = Button(this, null, android.R.attr.borderlessButtonStyle).apply {
        text = getString(R.string.brulion_action_ok)
        isAllCaps = false
        setTextColor(color(R.color.brulion_on_inverse))
        setTextSize(TypedValue.COMPLEX_UNIT_SP, 15f)
        background = GradientDrawable().apply {
          cornerRadius = dp(12).toFloat()
          setColor(color(R.color.brulion_inverse))
        }
        setOnClickListener { dismiss(reminder) }
      }
      row.addView(snooze, LinearLayout.LayoutParams(0, dp(56), 1f).apply { marginEnd = dp(12) })
      row.addView(dismiss, LinearLayout.LayoutParams(0, dp(56), 1f))
      root.addView(row, wrap(topMargin = dp(24)))
    } else {
      val slider = AlarmSlider(
        context = this,
        snoozeLabel = getString(R.string.brulion_action_snooze, snoozeMinutes),
        okLabel = getString(R.string.brulion_action_ok),
        hint = getString(R.string.brulion_alarm_slide_hint)
      ) { choice ->
        when (choice) {
          SlideGesture.Choice.SNOOZE -> snooze(reminder)
          SlideGesture.Choice.OK -> dismiss(reminder)
          SlideGesture.Choice.NONE -> Unit
        }
      }
      root.addView(slider, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(AlarmSlider.HEIGHT)).apply {
        topMargin = dp(24)
      })
    }

    // 7. "Open note" outlined button (48 dp)
    val open = Button(this, null, android.R.attr.borderlessButtonStyle).apply {
      text = getString(R.string.brulion_action_open)
      isAllCaps = false
      setTextColor(color(R.color.brulion_ink_muted))
      setTextSize(TypedValue.COMPLEX_UNIT_SP, 15f)
      background = GradientDrawable().apply {
        cornerRadius = dp(10).toFloat()
        setColor(color(R.color.brulion_ground))
        setStroke(dp(1), color(R.color.brulion_border_strong))
      }
      setOnClickListener {
        openNote(reminder)
      }
    }
    root.addView(open, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(48)).apply {
      topMargin = dp(16)
    })

    scroll.addView(
      root,
      FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
    )
    return scroll
  }

  private fun snooze(reminder: Reminder) {
    handled = true
    ReminderActions.snooze(this, reminder, snoozeMinutes)
    finish()
  }

  private fun dismiss(reminder: Reminder) {
    handled = true
    ReminderActions.dismiss(this, reminder.id)
    finish()
  }

  private fun wrap(topMargin: Int = 0): LinearLayout.LayoutParams =
    LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).also {
      it.topMargin = topMargin
    }

  private fun openNote(reminder: Reminder) {
    val keyguard = getSystemService(Context.KEYGUARD_SERVICE) as? KeyguardManager
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O && keyguard != null && keyguard.isKeyguardLocked) {
      keyguard.requestDismissKeyguard(
        this,
        object : KeyguardManager.KeyguardDismissCallback() {
          override fun onDismissSucceeded() {
            handled = true
            ReminderActions.dismiss(this@AlarmActivity, reminder.id)
            launchApp(reminder)
          }

          override fun onDismissCancelled() {
            handled = false
          }

          override fun onDismissError() {
            handled = false
          }
        }
      )
    } else {
      handled = true
      ReminderActions.dismiss(this, reminder.id)
      launchApp(reminder)
    }
  }

  private fun launchApp(reminder: Reminder) {
    val launch = ReminderNotifier.launchIntent(this, reminder)
    if (launch != null) startActivity(launch)
    finish()
  }
}
