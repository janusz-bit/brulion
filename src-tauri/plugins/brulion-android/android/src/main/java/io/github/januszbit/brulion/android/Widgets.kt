// Brulion — offline-first Markdown notes. SPDX-License-Identifier: AGPL-3.0-or-later

package io.github.januszbit.brulion.android

import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.Context
import android.os.Bundle

/**
 * Brulion's home-screen widgets: Tasks, Calendar, and Notes.
 */
abstract class BrulionWidget internal constructor(private val kind: WidgetKind) : AppWidgetProvider() {
  override fun onUpdate(context: Context, manager: AppWidgetManager, appWidgetIds: IntArray) {
    WidgetUpdater.refreshAll(context)
  }

  override fun onAppWidgetOptionsChanged(context: Context, manager: AppWidgetManager, appWidgetId: Int, newOptions: Bundle) {
    WidgetUpdater.refresh(context, kind, appWidgetId)
  }

  override fun onDeleted(context: Context, appWidgetIds: IntArray) {
    WidgetStore.forget(context, appWidgetIds)
  }
}

class TasksWidget : BrulionWidget(WidgetKind.TASKS)

class CalendarWidget : BrulionWidget(WidgetKind.CALENDAR)

class NotesWidget : BrulionWidget(WidgetKind.NOTES)
