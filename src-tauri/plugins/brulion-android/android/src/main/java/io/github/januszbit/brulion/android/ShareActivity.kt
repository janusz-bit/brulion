// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

package io.github.januszbit.brulion.android

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.OpenableColumns
import android.util.Log
import android.widget.Toast
import java.io.File
import java.io.IOException
import java.util.concurrent.atomic.AtomicInteger

/**
 * Exported share-sheet receiver (`ACTION_SEND` / `ACTION_SEND_MULTIPLE` for text, links, images,
 * and PDFs). Copies shared streams into `files/share-in/<stamp>-<n>/` on a background thread
 * (rejecting own-provider URIs), hands the JSON payload to [BrulionAndroidPlugin.deliverShare],
 * and brings Brulion's main activity to the front.
 */
class ShareActivity : Activity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    val intent = intent
    if (savedInstanceState != null || intent == null ||
      (intent.action != Intent.ACTION_SEND && intent.action != Intent.ACTION_SEND_MULTIPLE)
    ) {
      finish()
      return
    }
    val subject = safely { intent.getCharSequenceExtra(Intent.EXTRA_SUBJECT)?.toString() }
    val text = ShareIntent.limitText(safely { intent.getCharSequenceExtra(Intent.EXTRA_TEXT)?.toString() })
    val streams = streamsOf(intent)
    val type = intent.type
    val sourceApp = resolveSourceApp()
    val app = applicationContext
    Thread({
      val json =
        try {
          receive(app, subject, text, streams, type, sourceApp)
        } catch (e: RuntimeException) {
          Log.w(TAG, "cannot receive the share", e)
          null
        }
      runOnUiThread { finishWith(json) }
    }, "BrulionShare").start()
  }

  @Suppress("DEPRECATION")
  private fun resolveSourceApp(): String? =
    safely {
      val host = referrer?.host?.takeIf { it.isNotEmpty() && it != packageName } ?: return@safely null
      val info = packageManager.getApplicationInfo(host, 0)
      packageManager.getApplicationLabel(info)?.toString()?.takeIf { it.isNotBlank() }
    }

  private fun finishWith(json: String?) {
    if (json == null) {
      Toast.makeText(
        applicationContext,
        AppLanguage.localized(applicationContext).getString(R.string.brulion_share_nothing),
        Toast.LENGTH_SHORT
      ).show()
    } else {
      BrulionAndroidPlugin.deliverShare(json)
      packageManager.getLaunchIntentForPackage(packageName)?.let { launch ->
        launch.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
        try {
          startActivity(launch)
        } catch (e: RuntimeException) {
          Log.w(TAG, "cannot bring Brulion to the front", e)
        }
      }
    }
    finish()
  }

  private companion object {
    const val TAG = "BrulionShare"
    val counter = AtomicInteger()

    inline fun <T> safely(read: () -> T?): T? =
      try {
        read()
      } catch (e: RuntimeException) {
        Log.w(TAG, "malformed share extra", e)
        null
      }

    data class Stream(val uri: Uri, val onlyInClipData: Boolean)

    @Suppress("DEPRECATION")
    fun streamsOf(intent: Intent): List<Stream> {
      val out = LinkedHashSet<Uri>()
      safely {
        if (intent.action == Intent.ACTION_SEND_MULTIPLE) {
          val list =
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
              intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM, Uri::class.java)
            } else {
              intent.getParcelableArrayListExtra<Uri>(Intent.EXTRA_STREAM)
            }
          list?.filterNotNull()?.let { out.addAll(it) }
        } else {
          val uri =
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
              intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)
            } else {
              intent.getParcelableExtra<Uri>(Intent.EXTRA_STREAM)
            }
          uri?.let { out.add(it) }
        }
      }
      val extra = out.toSet()
      safely {
        val clip = intent.clipData
        if (clip != null) for (i in 0 until clip.itemCount) clip.getItemAt(i)?.uri?.let { out.add(it) }
      }
      return out.map { Stream(it, it !in extra) }
    }

    fun receive(
      context: Context,
      subject: String?,
      text: String?,
      streams: List<Stream>,
      type: String?,
      sourceApp: String?
    ): String? {
      val inbox = File(context.filesDir, ShareIntent.INBOX)
      val now = System.currentTimeMillis()
      removeLeftovers(inbox, now)
      val dir = File(inbox, ShareIntent.folderName(now, counter.incrementAndGet()))
      val files = ArrayList<ShareIntent.SharedFile>()
      var copied = 0
      for ((index, stream) in streams.withIndex()) {
        if (files.size >= 100) break
        val fallbackType = if (streams.size == 1 && !stream.onlyInClipData) type else null
        val file = copy(context, stream.uri, dir, index, fallbackType, copied)
        if (ShareIntent.isPreview(file, stream.onlyInClipData, subject, text)) continue
        if (file.error == null) copied++
        files.add(file)
      }
      if (ShareIntent.isEmpty(subject, text, files)) {
        dir.deleteRecursively()
        return null
      }
      val dirPath = if (dir.exists()) dir.absolutePath else null
      return ShareIntent.toJson(subject, text, dirPath, files, sourceApp).toString()
    }

    @Suppress("DEPRECATION")
    private fun ownProvider(context: Context, authority: String?): Boolean {
      val host = (authority ?: "").substringAfterLast('@')
      val provider = safely { context.packageManager.resolveContentProvider(host, 0) } ?: return false
      return provider.packageName == context.packageName
    }

    fun copy(context: Context, uri: Uri, dir: File, index: Int, type: String?, copied: Int): ShareIntent.SharedFile {
      val resolver = context.contentResolver
      if (uri.scheme != "content" || ShareIntent.isOwnAuthority(uri.authority, context.packageName) ||
        ownProvider(context, uri.authority)
      ) {
        return ShareIntent.SharedFile(null, uri.lastPathSegment, null, -1, "unreadable")
      }
      var name: String? = null
      var size = -1L
      try {
        resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE), null, null, null)?.use { c ->
          if (c.moveToFirst()) {
            val nameColumn = c.getColumnIndex(OpenableColumns.DISPLAY_NAME)
            val sizeColumn = c.getColumnIndex(OpenableColumns.SIZE)
            if (nameColumn >= 0 && !c.isNull(nameColumn)) name = c.getString(nameColumn)
            if (sizeColumn >= 0 && !c.isNull(sizeColumn)) size = c.getLong(sizeColumn)
          }
        }
      } catch (e: RuntimeException) {
        Log.w(TAG, "cannot query a shared stream", e)
      }
      if (name == null) name = uri.lastPathSegment
      val mime = safely { resolver.getType(uri) } ?: type
      if (copied >= ShareIntent.MAX_FILES) return ShareIntent.SharedFile(null, name, mime, size, "tooMany")
      if (!ShareIntent.isSupported(name, mime)) return ShareIntent.SharedFile(null, name, mime, size, "unsupported")
      if (size > ShareIntent.MAX_BYTES) return ShareIntent.SharedFile(null, name, mime, size, "tooLarge")
      val target = File(File(dir, index.toString()), ShareIntent.copyName(name, index))
      return try {
        target.parentFile?.mkdirs()
        var total = 0L
        val input = resolver.openInputStream(uri) ?: throw IOException("no stream")
        input.use { stream ->
          target.outputStream().use { out ->
            val buffer = ByteArray(64 * 1024)
            while (true) {
              val n = stream.read(buffer)
              if (n < 0) break
              total += n
              if (total > ShareIntent.MAX_BYTES) break
              out.write(buffer, 0, n)
            }
          }
        }
        if (total > ShareIntent.MAX_BYTES) {
          target.delete()
          ShareIntent.SharedFile(null, name, mime, total, "tooLarge")
        } else {
          ShareIntent.SharedFile(target.absolutePath, name, mime, total)
        }
      } catch (e: Exception) {
        Log.w(TAG, "cannot copy a shared stream", e)
        target.delete()
        ShareIntent.SharedFile(null, name, mime, size, "unreadable")
      }
    }

    fun removeLeftovers(inbox: File, now: Long) {
      val leftovers = inbox.listFiles() ?: return
      for (folder in leftovers) if (ShareIntent.isExpired(folder.name, now)) folder.deleteRecursively()
    }
  }
}
