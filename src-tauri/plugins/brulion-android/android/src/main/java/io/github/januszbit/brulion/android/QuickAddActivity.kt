// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

package io.github.januszbit.brulion.android

import android.app.Activity
import android.app.DatePickerDialog
import android.app.TimePickerDialog
import android.content.Context
import android.content.Intent
import android.graphics.PorterDuff
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.os.Bundle
import android.text.Editable
import android.text.InputType
import android.text.TextWatcher
import android.text.format.DateFormat
import android.util.TypedValue
import android.view.Gravity
import android.view.KeyEvent
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import android.view.inputmethod.EditorInfo
import android.widget.Button
import android.widget.EditText
import android.widget.HorizontalScrollView
import android.widget.LinearLayout
import android.widget.TextView
import android.widget.Toast
import androidx.core.content.ContextCompat
import androidx.core.view.AccessibilityDelegateCompat
import androidx.core.view.ViewCompat
import androidx.core.view.accessibility.AccessibilityNodeInfoCompat
import java.util.UUID

/**
 * Native Quick Add dialog opened from widgets, Quick Settings tiles, and launcher shortcuts.
 * Follows the Nocny 2 / Papier 2 palette (`brulion_*` colors) with a Note / Task toggle,
 * date/reminder chips, and draft preservation when dismissed.
 */
class QuickAddActivity : Activity() {
  private lateinit var input: EditText
  private lateinit var status: TextView
  private lateinit var addButton: Button
  private lateinit var noteTab: TextView
  private lateinit var taskTab: TextView
  private lateinit var taskChipsContainer: LinearLayout
  private val chips = HashMap<String, TextView>()
  private var kind = WidgetAction.KIND_TASK
  private var locale = "en"

  private var choice = QuickAdd.DayChoice.TODAY
  private var customDate: YmdDate? = null
  private var time: HmTime? = null
  private var alarm = false

  override fun attachBaseContext(newBase: Context) {
    locale = WidgetStore.snapshot(newBase).locale
    super.attachBaseContext(WidgetDates.localized(newBase, locale))
  }

  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    kind = if (intent?.getStringExtra(EXTRA_KIND) == WidgetAction.KIND_NOTE) WidgetAction.KIND_NOTE else WidgetAction.KIND_TASK
    savedInstanceState?.let { restore(it) }
    setContentView(build())
    val initialText = intent?.getStringExtra(Intent.EXTRA_TEXT)
    if (savedInstanceState == null) {
      val draft = getSharedPreferences(DRAFT_PREFS, Context.MODE_PRIVATE).getString(KEY_DRAFT, "") ?: ""
      input.setText(initialText ?: draft)
      if (!initialText.isNullOrEmpty() || draft.isNotEmpty()) {
        input.setSelection(input.text.length)
      }
    }
    window.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_STATE_ALWAYS_VISIBLE)
    input.requestFocus()
    applyMode()
    refreshChips()
    updateSaveButton()
  }

  override fun onNewIntent(intent: Intent) {
    super.onNewIntent(intent)
    val newKind = if (intent.getStringExtra(EXTRA_KIND) == WidgetAction.KIND_NOTE) WidgetAction.KIND_NOTE else WidgetAction.KIND_TASK
    setIntent(intent)
    kind = newKind
    choice = QuickAdd.DayChoice.TODAY
    customDate = null
    time = null
    alarm = false
    applyMode()
    refreshChips()
    status.text = ""
    status.visibility = View.GONE
    val incoming = intent.getStringExtra(Intent.EXTRA_TEXT)
    if (incoming != null) input.setText(incoming)
    updateSaveButton()
  }

  override fun onStop() {
    super.onStop()
    if (!isChangingConfigurations) {
      val text = if (::input.isInitialized) input.text?.toString().orEmpty() else ""
      getSharedPreferences(DRAFT_PREFS, Context.MODE_PRIVATE).edit()
        .putString(KEY_DRAFT, if (JournalAppend.qtTrim(text).isNotEmpty()) text else "")
        .apply()
      finish()
    }
  }

  override fun onSaveInstanceState(outState: Bundle) {
    super.onSaveInstanceState(outState)
    outState.putString("kind", kind)
    outState.putString("choice", choice.name)
    outState.putString("customDate", customDate?.toString())
    outState.putString("time", time?.let { JournalAppend.hhmm(it) })
    outState.putBoolean("alarm", alarm)
  }

  private fun restore(state: Bundle) {
    kind = state.getString("kind") ?: kind
    choice = QuickAdd.DayChoice.values().firstOrNull { it.name == state.getString("choice") } ?: QuickAdd.DayChoice.TODAY
    customDate = JournalAppend.parseDate(state.getString("customDate"))
    time = JournalAppend.parseTime(state.getString("time"))
    alarm = state.getBoolean("alarm")
  }

  private fun dp(value: Int): Int =
    TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, value.toFloat(), resources.displayMetrics).toInt()

  private fun color(res: Int): Int = ContextCompat.getColor(this, res)

  private fun pill(fillRes: Int, radiusDp: Int, strokeRes: Int? = null): GradientDrawable =
    GradientDrawable().apply {
      cornerRadius = dp(radiusDp).toFloat()
      setColor(color(fillRes))
      if (strokeRes != null) setStroke(dp(1), color(strokeRes))
    }

  private fun build(): View {
    val root = LinearLayout(this)
    root.orientation = LinearLayout.VERTICAL
    root.setPadding(dp(20), dp(14), dp(20), dp(14))
    root.background = pill(R.color.brulion_surface_raised, 20, R.color.brulion_border)

    // Drag handle bar
    val handle = View(this)
    handle.background = pill(R.color.brulion_border_strong, 2)
    root.addView(
      handle,
      LinearLayout.LayoutParams(dp(36), dp(4)).apply {
        gravity = Gravity.CENTER_HORIZONTAL
        bottomMargin = dp(12)
      }
    )

    // Segmented Note / Task switcher
    val switcher = LinearLayout(this)
    switcher.orientation = LinearLayout.HORIZONTAL
    switcher.setPadding(dp(3), dp(3), dp(3), dp(3))
    switcher.background = pill(R.color.brulion_surface, 10)
    noteTab = tabButton(R.string.brulion_quick_add_note) {
      kind = WidgetAction.KIND_NOTE
      applyMode()
    }
    taskTab = tabButton(R.string.brulion_quick_add_task) {
      kind = WidgetAction.KIND_TASK
      applyMode()
    }
    switcher.addView(noteTab, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
    switcher.addView(taskTab, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
    root.addView(switcher, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))

    input = EditText(this)
    input.id = R.id.quick_add_text
    input.setTextColor(color(R.color.brulion_ink))
    input.setHintTextColor(color(R.color.brulion_ink_faint))
    input.setTextSize(TypedValue.COMPLEX_UNIT_SP, 16f)
    input.setPadding(dp(14), dp(12), dp(14), dp(12))
    input.background = pill(R.color.brulion_surface, 10, R.color.brulion_border)
    input.minLines = 2
    input.maxLines = 5
    input.gravity = Gravity.TOP or Gravity.START
    input.addTextChangedListener(object : TextWatcher {
      override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) = Unit
      override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) = Unit
      override fun afterTextChanged(s: Editable?) = updateSaveButton()
    })
    root.addView(input, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).also { it.topMargin = dp(12) })

    taskChipsContainer = LinearLayout(this)
    taskChipsContainer.orientation = LinearLayout.VERTICAL
    val days = chipRow(taskChipsContainer)
    days.addView(chip(CHIP_TODAY, R.string.brulion_quick_add_today) { pick(QuickAdd.DayChoice.TODAY) })
    days.addView(chip(CHIP_TOMORROW, R.string.brulion_quick_add_tomorrow) { pick(QuickAdd.DayChoice.TOMORROW) })
    days.addView(chip(CHIP_NONE, R.string.brulion_quick_add_no_date) { pick(QuickAdd.DayChoice.NONE); time = null; alarm = false; refreshChips() })
    days.addView(chip(CHIP_DATE, R.string.brulion_quick_add_date) { pickDate() })
    val times = chipRow(taskChipsContainer)
    times.addView(chip(CHIP_TIME, R.string.brulion_quick_add_time) { pickTime() })
    times.addView(chip(CHIP_ALARM, R.string.brulion_quick_add_alarm) { alarm = !alarm && time != null; refreshChips() })
    root.addView(taskChipsContainer, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))

    status = TextView(this)
    status.id = R.id.quick_add_status
    status.setTextColor(color(R.color.brulion_ink_muted))
    status.setTextSize(TypedValue.COMPLEX_UNIT_SP, 13f)
    status.visibility = View.GONE
    root.addView(status, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))

    val buttons = LinearLayout(this)
    buttons.orientation = LinearLayout.HORIZONTAL
    buttons.gravity = Gravity.END or Gravity.CENTER_VERTICAL
    val close = Button(this, null, android.R.attr.borderlessButtonStyle)
    close.setText(R.string.brulion_quick_add_close)
    close.setTextColor(color(R.color.brulion_ink_muted))
    close.isAllCaps = false
    close.minHeight = dp(48)
    close.setOnClickListener {
      getSharedPreferences(DRAFT_PREFS, Context.MODE_PRIVATE).edit().remove(KEY_DRAFT).apply()
      input.setText("")
      finish()
    }
    addButton = Button(this, null, android.R.attr.borderlessButtonStyle)
    addButton.id = R.id.quick_add_add
    addButton.setText(R.string.brulion_quick_add_add)
    addButton.setTextColor(color(R.color.brulion_on_accent))
    addButton.isAllCaps = false
    addButton.minHeight = dp(48)
    addButton.setPadding(dp(20), 0, dp(20), 0)
    addButton.background = pill(R.color.brulion_accent, 10)
    addButton.setOnClickListener { add() }
    buttons.addView(close, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, dp(48)).apply { marginEnd = dp(8) })
    buttons.addView(addButton, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, dp(48)))
    root.addView(buttons, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).also { it.topMargin = dp(10) })
    return root
  }

  private fun tabButton(labelRes: Int, onClick: () -> Unit): TextView =
    TextView(this).apply {
      setText(labelRes)
      gravity = Gravity.CENTER
      setTextSize(TypedValue.COMPLEX_UNIT_SP, 14f)
      minHeight = dp(48)
      setPadding(dp(8), dp(10), dp(8), dp(10))
      isClickable = true
      isFocusable = true
      ViewCompat.setAccessibilityDelegate(
        this,
        object : AccessibilityDelegateCompat() {
          override fun onInitializeAccessibilityNodeInfo(host: View, info: AccessibilityNodeInfoCompat) {
            super.onInitializeAccessibilityNodeInfo(host, info)
            info.className = Button::class.java.name
            info.isSelected = host.isSelected
            info.isCheckable = true
            info.isChecked = host.isSelected
          }
        }
      )
      setOnClickListener { onClick() }
    }

  private fun applyMode() {
    val isTask = kind == WidgetAction.KIND_TASK
    noteTab.isSelected = !isTask
    noteTab.background = if (!isTask) pill(R.color.brulion_surface_raised2, 8) else null
    noteTab.setTextColor(color(if (!isTask) R.color.brulion_ink else R.color.brulion_ink_muted))
    noteTab.typeface = if (!isTask) Typeface.DEFAULT_BOLD else Typeface.DEFAULT
    taskTab.isSelected = isTask
    taskTab.background = if (isTask) pill(R.color.brulion_surface_raised2, 8) else null
    taskTab.setTextColor(color(if (isTask) R.color.brulion_ink else R.color.brulion_ink_muted))
    taskTab.typeface = if (isTask) Typeface.DEFAULT_BOLD else Typeface.DEFAULT
    taskChipsContainer.visibility = if (isTask) View.VISIBLE else View.GONE
    val hintRes = if (isTask) R.string.brulion_quick_add_task_hint else R.string.brulion_quick_add_note_hint
    input.setHint(hintRes)
    input.contentDescription = getString(hintRes)
    if (isTask) {
      input.inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_CAP_SENTENCES
      input.imeOptions = EditorInfo.IME_ACTION_DONE
      input.setOnEditorActionListener { _, actionId, event ->
        if (actionId == EditorInfo.IME_ACTION_DONE || event?.keyCode == KeyEvent.KEYCODE_ENTER) {
          add()
          true
        } else {
          false
        }
      }
    } else {
      input.inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_CAP_SENTENCES or InputType.TYPE_TEXT_FLAG_MULTI_LINE
      input.imeOptions = EditorInfo.IME_ACTION_NONE
      input.setOnEditorActionListener(null)
    }
  }

  private fun updateSaveButton() {
    val hasText = JournalAppend.qtTrim(input.text?.toString().orEmpty()).isNotEmpty()
    addButton.isEnabled = hasText
    addButton.alpha = if (hasText) 1f else 0.4f
  }

  private fun chipRow(root: LinearLayout): LinearLayout {
    val scroll = HorizontalScrollView(this)
    scroll.isHorizontalScrollBarEnabled = false
    val row = LinearLayout(this)
    row.orientation = LinearLayout.HORIZONTAL
    scroll.addView(row)
    root.addView(scroll, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).also { it.topMargin = dp(10) })
    return row
  }

  private fun chip(key: String, text: Int, onClick: () -> Unit): TextView {
    val chip = TextView(this)
    chip.setText(text)
    chip.setBackgroundResource(R.drawable.quick_add_chip)
    chip.setTextColor(color(R.color.brulion_ink_muted))
    chip.setTextSize(TypedValue.COMPLEX_UNIT_SP, 14f)
    chip.minHeight = dp(48)
    chip.minWidth = dp(48)
    chip.gravity = Gravity.CENTER
    chip.setPadding(dp(14), dp(10), dp(14), dp(10))
    chip.isClickable = true
    chip.isFocusable = true
    chip.setOnClickListener { onClick() }
    chip.layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).also { it.marginEnd = dp(8) }
    chips[key] = chip
    return chip
  }

  private fun pick(day: QuickAdd.DayChoice) {
    choice = day
    customDate = null
    refreshChips()
  }

  private fun pickDate() {
    val today = YmdDate.today()
    val start = QuickAdd.resolveDay(choice, customDate, today) ?: today
    DatePickerDialog(this, { _, year, month, dayOfMonth ->
      val date = YmdDate(year, month + 1, dayOfMonth)
      val now = YmdDate.today()
      when (date) {
        now -> pick(QuickAdd.DayChoice.TODAY)
        now.plusDays(1) -> pick(QuickAdd.DayChoice.TOMORROW)
        else -> {
          choice = QuickAdd.DayChoice.DATE
          customDate = date
          refreshChips()
        }
      }
    }, start.year, start.month - 1, start.day).show()
  }

  private fun pickTime() {
    val start = time ?: HmTime(9, 0)
    TimePickerDialog(this, { _, hour, minute ->
      time = HmTime(hour, minute)
      if (choice == QuickAdd.DayChoice.NONE) choice = QuickAdd.DayChoice.TODAY
      refreshChips()
    }, start.hour, start.minute, DateFormat.is24HourFormat(this)).show()
  }

  private fun refreshChips() {
    if (chips.isEmpty()) return
    val today = YmdDate.today()
    styleDateChip(chips[CHIP_TODAY], choice == QuickAdd.DayChoice.TODAY)
    styleDateChip(chips[CHIP_TOMORROW], choice == QuickAdd.DayChoice.TOMORROW)
    styleDateChip(chips[CHIP_NONE], choice == QuickAdd.DayChoice.NONE)
    chips[CHIP_DATE]?.let {
      val date = customDate.takeIf { choice == QuickAdd.DayChoice.DATE }
      styleDateChip(it, date != null)
      it.text = if (date != null) WidgetDates.short(date, locale, today.year) else getString(R.string.brulion_quick_add_date)
    }
    chips[CHIP_TIME]?.let {
      val selected = time != null
      it.isSelected = selected
      it.background = if (selected) pill(R.color.brulion_amber_bg, 24) else pill(R.color.brulion_surface, 24, R.color.brulion_border)
      it.setTextColor(color(if (selected) R.color.brulion_amber else R.color.brulion_ink_muted))
      it.typeface = if (selected) Typeface.MONOSPACE else Typeface.DEFAULT
      if (selected) {
        val bell = ContextCompat.getDrawable(this, R.drawable.alarm_ic_bell)?.mutate()
        val iconSize = dp(14)
        bell?.setBounds(0, 0, iconSize, iconSize)
        @Suppress("DEPRECATION")
        bell?.setColorFilter(color(R.color.brulion_amber), PorterDuff.Mode.SRC_IN)
        it.setCompoundDrawablesRelative(bell, null, null, null)
        it.compoundDrawablePadding = dp(6)
        it.text = time?.let { t -> JournalAppend.hhmm(t) }
      } else {
        it.setCompoundDrawablesRelative(null, null, null, null)
        it.text = getString(R.string.brulion_quick_add_time)
      }
    }
    chips[CHIP_ALARM]?.let {
      if (time == null) alarm = false
      it.isEnabled = time != null
      it.isSelected = alarm
      it.background = if (alarm) pill(R.color.brulion_amber_bg, 24) else pill(R.color.brulion_surface, 24, R.color.brulion_border)
      it.setTextColor(color(if (alarm) R.color.brulion_amber else R.color.brulion_ink_muted))
      it.alpha = if (time != null) 1f else 0.45f
    }
  }

  private fun styleDateChip(view: TextView?, selected: Boolean) {
    if (view == null) return
    view.isSelected = selected
    view.background = if (selected) pill(R.color.brulion_surface_raised2, 24, R.color.brulion_border_strong) else pill(R.color.brulion_surface, 24, R.color.brulion_border)
    view.setTextColor(color(if (selected) R.color.brulion_ink else R.color.brulion_ink_muted))
  }

  private fun add() {
    val text = input.text?.toString() ?: ""
    if (JournalAppend.qtTrim(text).isEmpty()) return
    val now = YmdDateTime.now()
    val day = QuickAdd.resolveDay(choice, customDate, now.date)
    val action =
      WidgetAction(
        id = UUID.randomUUID().toString(),
        kind = kind,
        text = text,
        date = if (kind == WidgetAction.KIND_TASK) day?.toString() ?: "" else "",
        time = if (kind == WidgetAction.KIND_TASK) time?.let { JournalAppend.hhmm(it) } ?: "" else "",
        alarm = kind == WidgetAction.KIND_TASK && alarm && time != null,
        added = now.toString().take(16)
      )
    val outcome = QuickAdd.add(this, action, now)
    val msgRes = when (outcome) {
      QuickAdd.Outcome.WRITTEN -> R.string.brulion_quick_add_added
      QuickAdd.Outcome.QUEUED -> R.string.brulion_quick_add_queued
      QuickAdd.Outcome.EMPTY -> return
    }
    getSharedPreferences(DRAFT_PREFS, Context.MODE_PRIVATE).edit().remove(KEY_DRAFT).apply()
    input.setText("")
    Toast.makeText(applicationContext, msgRes, Toast.LENGTH_SHORT).show()
    finish()
  }

  internal companion object {
    const val EXTRA_KIND = "io.github.januszbit.brulion.android.extra.QUICK_ADD_KIND"
    private const val DRAFT_PREFS = "io.github.januszbit.brulion.android.quick-add-draft"
    private const val KEY_DRAFT = "draft"
    private const val CHIP_TODAY = "today"
    private const val CHIP_TOMORROW = "tomorrow"
    private const val CHIP_NONE = "none"
    private const val CHIP_DATE = "date"
    private const val CHIP_TIME = "time"
    private const val CHIP_ALARM = "alarm"
  }
}
