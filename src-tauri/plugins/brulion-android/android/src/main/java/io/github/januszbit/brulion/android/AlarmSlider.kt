// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

package io.github.januszbit.brulion.android

import android.animation.Animator
import android.animation.AnimatorListenerAdapter
import android.animation.ObjectAnimator
import android.animation.ValueAnimator
import android.annotation.SuppressLint
import android.content.Context
import android.graphics.PorterDuff
import android.graphics.drawable.GradientDrawable
import android.os.Build
import android.os.Bundle
import android.util.TypedValue
import android.view.Gravity
import android.view.HapticFeedbackConstants
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import android.view.ViewGroup
import android.view.accessibility.AccessibilityNodeInfo
import android.view.animation.AccelerateDecelerateInterpolator
import android.view.animation.OvershootInterpolator
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.TextView
import androidx.core.content.ContextCompat
import kotlin.math.abs

/**
 * Pure gesture math for [AlarmSlider] (tested on JVM in `SlideGestureTest`).
 */
internal object SlideGesture {
  enum class Choice { NONE, SNOOZE, OK }

  const val THRESHOLD = 0.7f

  fun clamp(offset: Float, reach: Float): Float = if (reach <= 0f) 0f else offset.coerceIn(-reach, reach)

  fun choice(offset: Float, reach: Float): Choice {
    if (reach <= 0f) return Choice.NONE
    val share = clamp(offset, reach) / reach
    return when {
      share <= -THRESHOLD -> Choice.SNOOZE
      share >= THRESHOLD -> Choice.OK
      else -> Choice.NONE
    }
  }

  fun progress(offset: Float, reach: Float): Float = if (reach <= 0f) 0f else abs(clamp(offset, reach)) / reach
}

/**
 * Full-screen alarm slide-to-act control styled with the Nocny 2 / Papier 2 palette:
 * 72 dp `brulion_surface_raised` track with 1 dp `brulion_border`, neutral 60 dp `brulion_inverse`
 * thumb with `brulion_on_inverse` bell icon, "‹ Snooze 10 min" (the length of the app's settings)
 * on the left and "Dismiss ›" on the right. Requires sliding past 70% reach to confirm (taps shake
 * instead of dismissing).
 */
@SuppressLint("ViewConstructor")
internal class AlarmSlider(
  context: Context,
  private val snoozeLabel: String,
  private val okLabel: String,
  hint: String,
  private val onChoice: (SlideGesture.Choice) -> Unit
) : FrameLayout(context) {
  private val knobSize = dp(KNOB)
  private val knob = FrameLayout(context)
  private val left = label("‹  $snoozeLabel", Gravity.START or Gravity.CENTER_VERTICAL)
  private val right = label("$okLabel  ›", Gravity.END or Gravity.CENTER_VERTICAL)
  private val trackDrawable = GradientDrawable()
  private val animated =
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) ValueAnimator.areAnimatorsEnabled() else true
  private var nudge: ObjectAnimator? = null

  private val colorTrack = ContextCompat.getColor(context, R.color.brulion_surface_raised)
  private val colorTrackBorder = ContextCompat.getColor(context, R.color.brulion_border)
  private val colorTrackDismiss = ContextCompat.getColor(context, R.color.brulion_surface_raised2)
  private val colorTrackSnooze = ContextCompat.getColor(context, R.color.brulion_amber_bg)
  private val colorKnob = ContextCompat.getColor(context, R.color.brulion_inverse)
  private val colorOnKnob = ContextCompat.getColor(context, R.color.brulion_on_inverse)
  private val colorLabelMuted = ContextCompat.getColor(context, R.color.brulion_ink_muted)
  private val colorLabelActive = ContextCompat.getColor(context, R.color.brulion_ink)

  private var reach = 0f
  private var grab = 0f
  private var dragging = false
  private var downX = 0f
  private var moved = false
  private val touchSlop = ViewConfiguration.get(context).scaledTouchSlop
  private var armed = SlideGesture.Choice.NONE
  private var chosen = false

  init {
    layoutDirection = View.LAYOUT_DIRECTION_LTR
    trackDrawable.cornerRadius = dp(HEIGHT).toFloat()
    trackDrawable.setColor(colorTrack)
    trackDrawable.setStroke(dp(1), colorTrackBorder)
    background = trackDrawable
    contentDescription = hint
    isFocusable = true

    addView(left, LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.MATCH_PARENT, Gravity.START).also {
      it.leftMargin = dp(LABEL_MARGIN)
    })
    addView(right, LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.MATCH_PARENT, Gravity.END).also {
      it.rightMargin = dp(LABEL_MARGIN)
    })

    val disc = GradientDrawable()
    disc.shape = GradientDrawable.OVAL
    disc.setColor(colorKnob)
    knob.background = disc
    knob.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
    val bell = ImageView(context)
    bell.setImageResource(R.drawable.alarm_ic_bell)
    bell.setColorFilter(colorOnKnob, PorterDuff.Mode.SRC_IN)
    knob.addView(bell, LayoutParams(dp(BELL), dp(BELL), Gravity.CENTER))
    addView(knob, LayoutParams(knobSize, knobSize, Gravity.CENTER))
  }

  private fun dp(value: Int): Int =
    TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, value.toFloat(), resources.displayMetrics).toInt()

  private fun label(text: String, gravity: Int): TextView {
    val view = TextView(context)
    view.text = text
    view.gravity = gravity
    view.setTextColor(colorLabelMuted)
    view.setTextSize(TypedValue.COMPLEX_UNIT_SP, 14f)
    view.maxLines = 2
    view.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
    return view
  }

  override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
    super.onSizeChanged(w, h, oldw, oldh)
    val inset = (h - knobSize) / 2f
    reach = ((w - knobSize) / 2f - inset).coerceAtLeast(0f)
    val room = ((w - knobSize) / 2 - dp(LABEL_MARGIN) - dp(8)).coerceAtLeast(0)
    left.maxWidth = room
    right.maxWidth = room
  }

  override fun onAttachedToWindow() {
    super.onAttachedToWindow()
    startNudge()
  }

  override fun onDetachedFromWindow() {
    stopNudge()
    knob.animate().cancel()
    super.onDetachedFromWindow()
  }

  override fun onTouchEvent(event: MotionEvent): Boolean {
    if (chosen) return true
    when (event.actionMasked) {
      MotionEvent.ACTION_DOWN -> {
        if (!onKnob(event.x)) return false
        stopNudge()
        knob.animate().cancel()
        grab = event.x - knob.translationX
        downX = event.x
        moved = false
        dragging = true
        parent?.requestDisallowInterceptTouchEvent(true)
      }
      MotionEvent.ACTION_MOVE -> if (dragging) {
        if (abs(event.x - downX) > touchSlop) moved = true
        moveTo(event.x - grab)
      }
      MotionEvent.ACTION_UP -> if (dragging) {
        dragging = false
        val choice = SlideGesture.choice(knob.translationX, reach)
        when {
          choice != SlideGesture.Choice.NONE -> choose(choice)
          moved -> springBack()
          else -> performClick()
        }
      }
      MotionEvent.ACTION_CANCEL -> if (dragging) {
        dragging = false
        springBack()
      }
    }
    return true
  }

  override fun performClick(): Boolean {
    val handled = super.performClick()
    if (chosen) return handled
    resetVisuals()
    knob.translationX = 0f
    if (!animated) return true
    val step = dp(NUDGE).toFloat()
    val shake = ObjectAnimator.ofFloat(knob, View.TRANSLATION_X, 0f, -step, step, -step / 2f, step / 2f, 0f)
    shake.duration = SHAKE_MS
    shake.addListener(object : AnimatorListenerAdapter() {
      override fun onAnimationEnd(animation: Animator) {
        if (nudge !== animation) return
        nudge = null
        startNudge()
      }
    })
    nudge = shake
    shake.start()
    return true
  }

  private fun onKnob(x: Float): Boolean {
    val centre = width / 2f + knob.translationX
    return abs(x - centre) <= knobSize / 2f + dp(KNOB_SLACK)
  }

  private fun resetVisuals() {
    left.alpha = 1f
    right.alpha = 1f
    left.setTextColor(colorLabelMuted)
    right.setTextColor(colorLabelMuted)
    trackDrawable.setColor(colorTrack)
  }

  private fun moveTo(offset: Float) {
    val x = SlideGesture.clamp(offset, reach)
    knob.translationX = x
    val share = SlideGesture.progress(x, reach)
    left.alpha = if (x > 0f) 1f - share else 1f
    right.alpha = if (x < 0f) 1f - share else 1f
    left.setTextColor(if (x < -dp(8)) colorLabelActive else colorLabelMuted)
    right.setTextColor(if (x > dp(8)) colorLabelActive else colorLabelMuted)
    trackDrawable.setColor(
      when {
        x < -dp(8) -> colorTrackSnooze
        x > dp(8) -> colorTrackDismiss
        else -> colorTrack
      }
    )
    val choice = SlideGesture.choice(x, reach)
    if (choice != armed) {
      armed = choice
      if (choice != SlideGesture.Choice.NONE) {
        performHapticFeedback(
          if (Build.VERSION.SDK_INT >= 34) HapticFeedbackConstants.GESTURE_THRESHOLD_ACTIVATE
          else HapticFeedbackConstants.CLOCK_TICK
        )
      }
    }
  }

  private fun springBack() {
    armed = SlideGesture.Choice.NONE
    resetVisuals()
    if (!animated) {
      knob.translationX = 0f
      return
    }
    knob.animate()
      .translationX(0f)
      .setDuration(SPRING_MS)
      .setInterpolator(OvershootInterpolator(1.2f))
      .withEndAction { startNudge() }
      .start()
  }

  private fun choose(choice: SlideGesture.Choice) {
    if (chosen || choice == SlideGesture.Choice.NONE) return
    chosen = true
    stopNudge()
    performHapticFeedback(
      if (Build.VERSION.SDK_INT >= 30) HapticFeedbackConstants.CONFIRM else HapticFeedbackConstants.VIRTUAL_KEY
    )
    val end = if (choice == SlideGesture.Choice.SNOOZE) -reach else reach
    left.alpha = if (choice == SlideGesture.Choice.SNOOZE) 1f else 0f
    right.alpha = if (choice == SlideGesture.Choice.OK) 1f else 0f
    if (!animated) {
      knob.translationX = end
      onChoice(choice)
      return
    }
    knob.animate().translationX(end).setDuration(FINISH_MS).withEndAction { onChoice(choice) }.start()
  }

  private fun startNudge() {
    if (!animated || chosen || dragging || nudge != null) return
    val step = dp(NUDGE).toFloat()
    val animator = ObjectAnimator.ofFloat(knob, View.TRANSLATION_X, 0f, -step, 0f, step, 0f, 0f, 0f)
    animator.duration = NUDGE_MS
    animator.repeatCount = ValueAnimator.INFINITE
    animator.interpolator = AccelerateDecelerateInterpolator()
    animator.start()
    nudge = animator
  }

  private fun stopNudge() {
    val running = nudge
    nudge = null
    running?.cancel()
  }

  override fun onKeyDown(keyCode: Int, event: KeyEvent): Boolean =
    when (keyCode) {
      KeyEvent.KEYCODE_DPAD_LEFT -> {
        choose(SlideGesture.Choice.SNOOZE)
        true
      }
      KeyEvent.KEYCODE_DPAD_RIGHT -> {
        choose(SlideGesture.Choice.OK)
        true
      }
      else -> super.onKeyDown(keyCode, event)
    }

  override fun onInitializeAccessibilityNodeInfo(info: AccessibilityNodeInfo) {
    super.onInitializeAccessibilityNodeInfo(info)
    info.addAction(AccessibilityNodeInfo.AccessibilityAction(R.id.brulion_alarm_action_snooze, snoozeLabel))
    info.addAction(AccessibilityNodeInfo.AccessibilityAction(R.id.brulion_alarm_action_ok, okLabel))
  }

  override fun performAccessibilityAction(action: Int, arguments: Bundle?): Boolean =
    when (action) {
      R.id.brulion_alarm_action_snooze -> {
        choose(SlideGesture.Choice.SNOOZE)
        true
      }
      R.id.brulion_alarm_action_ok -> {
        choose(SlideGesture.Choice.OK)
        true
      }
      else -> super.performAccessibilityAction(action, arguments)
    }

  companion object {
    const val HEIGHT = 72

    private const val KNOB = 60
    private const val BELL = 26
    private const val KNOB_SLACK = 12
    private const val LABEL_MARGIN = 20
    private const val NUDGE = 12
    private const val NUDGE_MS = 3200L
    private const val SPRING_MS = 200L
    private const val SHAKE_MS = 450L
    private const val FINISH_MS = 140L
  }
}
