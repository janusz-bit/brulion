// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

package io.github.januszbit.brulion.android

import android.annotation.SuppressLint
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.ShortcutInfo
import android.content.pm.ShortcutManager
import android.graphics.drawable.Icon
import android.net.Uri
import android.os.Build
import android.service.quicksettings.Tile
import android.service.quicksettings.TileService
import android.util.Log
import androidx.annotation.RequiresApi

/**
 * Quick Settings tiles and dynamic launcher shortcuts (Android 7.1+).
 */
internal object QuickEntry {
  fun quickAddIntent(context: Context, kind: String): Intent =
    Intent(context, QuickAddActivity::class.java)
      .putExtra(QuickAddActivity.EXTRA_KIND, kind)
      .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)

  fun addressIntent(context: Context, uri: String): Intent =
    Intent(Intent.ACTION_VIEW, Uri.parse(uri), context, AutomationActivity::class.java)
      .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)

  fun publishShortcuts(
    context: Context,
    noteLabel: String? = null,
    taskLabel: String? = null,
    todayLabel: String? = null,
    searchLabel: String? = null
  ): Int {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.N_MR1) return 0
    return publishShortcutsApi25(context, noteLabel, taskLabel, todayLabel, searchLabel)
  }

  @RequiresApi(Build.VERSION_CODES.N_MR1)
  private fun publishShortcutsApi25(
    context: Context,
    noteLabel: String?,
    taskLabel: String?,
    todayLabel: String?,
    searchLabel: String?
  ): Int {
    val app = context.applicationContext
    val manager = app.getSystemService(ShortcutManager::class.java) ?: return 0
    val text = AppLanguage.localized(app)
    fun shortcut(id: String, label: String, icon: Int, intent: Intent) =
      ShortcutInfo.Builder(app, id)
        .setShortLabel(label)
        .setIcon(Icon.createWithResource(app, icon))
        .setIntent(intent.setAction(intent.action ?: Intent.ACTION_VIEW))
        .build()
    val shortcuts = listOf(
      shortcut(
        "quick-note",
        noteLabel?.takeIf { it.isNotBlank() } ?: text.getString(R.string.brulion_shortcut_note),
        R.drawable.ic_shortcut_note,
        quickAddIntent(app, WidgetAction.KIND_NOTE)
      ),
      shortcut(
        "new-task",
        taskLabel?.takeIf { it.isNotBlank() } ?: text.getString(R.string.brulion_shortcut_task),
        R.drawable.ic_shortcut_task,
        quickAddIntent(app, WidgetAction.KIND_TASK)
      ),
      shortcut(
        "today",
        todayLabel?.takeIf { it.isNotBlank() } ?: text.getString(R.string.brulion_shortcut_today),
        R.drawable.ic_shortcut_today,
        addressIntent(app, "brulion://today")
      ),
      shortcut(
        "search",
        searchLabel?.takeIf { it.isNotBlank() } ?: text.getString(R.string.brulion_shortcut_search),
        R.drawable.ic_shortcut_search,
        addressIntent(app, "brulion://search")
      )
    )
    return try {
      manager.dynamicShortcuts = shortcuts
      shortcuts.size
    } catch (e: RuntimeException) {
      Log.w(Automation.TAG, "cannot publish the launcher shortcuts", e)
      0
    }
  }

  @SuppressLint("StartActivityAndCollapseDeprecated")
  fun open(service: TileService, intent: Intent) {
    try {
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
        val pending = PendingIntent.getActivity(
          service, intent.component.hashCode(), intent, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        )
        service.startActivityAndCollapse(pending)
      } else {
        @Suppress("DEPRECATION")
        service.startActivityAndCollapse(intent)
      }
    } catch (e: RuntimeException) {
      Log.w(Automation.TAG, "the tile cannot open its window", e)
    }
  }
}

class QuickNoteTileService : TileService() {
  override fun onStartListening() {
    super.onStartListening()
    qsTile?.apply {
      label = AppLanguage.localized(this@QuickNoteTileService).getString(R.string.brulion_tile_note)
      state = Tile.STATE_INACTIVE
      updateTile()
    }
  }

  override fun onClick() {
    super.onClick()
    QuickEntry.open(this, QuickEntry.quickAddIntent(this, WidgetAction.KIND_NOTE))
  }
}

class QuickTaskTileService : TileService() {
  override fun onStartListening() {
    super.onStartListening()
    qsTile?.apply {
      label = AppLanguage.localized(this@QuickTaskTileService).getString(R.string.brulion_tile_task)
      state = Tile.STATE_INACTIVE
      updateTile()
    }
  }

  override fun onClick() {
    super.onClick()
    QuickEntry.open(this, QuickEntry.quickAddIntent(this, WidgetAction.KIND_TASK))
  }
}
