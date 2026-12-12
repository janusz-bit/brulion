// Brulion — offline-first Markdown notes. SPDX-License-Identifier: AGPL-3.0-or-later

package io.github.januszbit.brulion.android

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Environment
import android.os.Handler
import android.os.Looper
import android.util.Log
import androidx.core.content.FileProvider
import java.io.File
import java.lang.ref.WeakReference
import java.util.concurrent.Executors

/**
 * Dedicated `FileProvider` subclass so our `${applicationId}.brulionprovider` authority does not
 * collide with Tauri's host-app `androidx.core.content.FileProvider` during manifest merging.
 */
class BrulionFileProvider : FileProvider()

/**
 * Opens a vault file in an external Android viewer via `ACTION_VIEW` and Brulion's non-exported
 * `FileProvider` (`${packageName}.brulionprovider`).
 */
internal object OpenWith {
  private const val TAG = "BrulionOpenWith"

  const val STARTED = 0
  const val NO_APP = 1
  const val FAILED = 2
  const val COPYING = 3

  private val copier = Executors.newSingleThreadExecutor()

  fun statusName(code: Int): String =
    when (code) {
      STARTED -> "started"
      COPYING -> "copying"
      NO_APP -> "no_app"
      else -> "failed"
    }

  fun view(context: Context, path: String, mime: String): Int {
    val file = File(path)
    if (!file.isFile) return FAILED
    val authority = context.packageName + ".brulionprovider"
    val roots = listOfNotNull(
      context.filesDir?.path,
      context.cacheDir?.path,
      context.getExternalFilesDir(null)?.path,
      context.externalCacheDir?.path,
      sharedStorage()
    )
    val canonicalRoots = roots.mapNotNull {
      try {
        File(it).canonicalPath
      } catch (_: Exception) {
        null
      }
    }
    val direct = if (insideRoots(file.canonicalPath, canonicalRoots)) uriOf(context, authority, file) else null
    if (direct != null) return start(context, direct, mime)
    val app = context.applicationContext
    val caller = WeakReference(context)
    copier.execute {
      val copy = try {
        copyToCache(app, file)
      } catch (e: Exception) {
        Log.w(TAG, "cannot copy $path: $e")
        null
      }
      Handler(Looper.getMainLooper()).post {
        val uri = copy?.let { uriOf(app, authority, it) }
        if (uri == null) {
          Log.w(TAG, "no URI for $path")
          return@post
        }
        val code = start(caller.get() ?: app, uri, mime)
        if (code != STARTED) Log.w(TAG, "could not open the copy of $path: $code")
      }
    }
    return COPYING
  }

  @Suppress("DEPRECATION")
  private fun sharedStorage(): String? = Environment.getExternalStorageDirectory()?.path

  private fun uriOf(context: Context, authority: String, file: File): Uri? =
    try {
      FileProvider.getUriForFile(context, authority, file)
    } catch (_: IllegalArgumentException) {
      null
    }

  private fun start(context: Context, uri: Uri, mime: String): Int {
    val intent = Intent(Intent.ACTION_VIEW).setDataAndType(uri, mime).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    if (context !is Activity) intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    return try {
      context.startActivity(intent)
      STARTED
    } catch (_: ActivityNotFoundException) {
      NO_APP
    } catch (e: Exception) {
      Log.w(TAG, "cannot start a viewer: $e")
      FAILED
    }
  }

  private fun copyToCache(context: Context, file: File): File {
    val dir = File(context.cacheDir, "open")
    dir.mkdirs()
    dir.listFiles()?.forEach { it.delete() }
    val copy = File(dir, copyName(file.name))
    file.inputStream().use { input -> copy.outputStream().use { input.copyTo(it) } }
    return copy
  }

  fun copyName(name: String): String {
    var clean = name.filter { it != '/' && it != '\\' && it >= ' ' && it != '\u007f' }.trim().trimStart('.')
    if (clean.isEmpty()) return "plik.pdf"
    if (clean.length > 120) {
      val dot = clean.lastIndexOf('.')
      val ext = if (dot > 0 && clean.length - dot <= 10) clean.substring(dot) else ""
      clean = clean.substring(0, 120 - ext.length) + ext
    }
    return clean
  }

  fun insideRoots(path: String, roots: List<String>): Boolean =
    roots.any { root -> root.isNotEmpty() && (path == root || path.startsWith(root.trimEnd('/') + "/")) }
}
