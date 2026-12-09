// Brulion — offline-first Markdown notes. SPDX-License-Identifier: AGPL-3.0-or-later

package io.github.januszbit.brulion.android

import android.app.Activity
import android.content.Context
import android.os.Bundle
import android.os.CancellationSignal
import android.os.ParcelFileDescriptor
import android.print.PageRange
import android.print.PrintAttributes
import android.print.PrintDocumentAdapter
import android.print.PrintDocumentInfo
import android.print.PrintManager
import android.util.Log
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.io.IOException

/**
 * Hands a generated PDF file to Android's system `PrintManager` dialog.
 */
internal object PdfPrint {
  private const val TAG = "BrulionPrint"

  fun print(activity: Activity, file: File, name: String): Boolean {
    if (!file.isFile) return false
    val manager = activity.getSystemService(Context.PRINT_SERVICE) as? PrintManager ?: return false
    return try {
      manager.print(name, FileAdapter(file, name), PrintAttributes.Builder().build())
      true
    } catch (e: RuntimeException) {
      Log.w(TAG, "print failed", e)
      false
    }
  }

  private class FileAdapter(private val file: File, private val name: String) : PrintDocumentAdapter() {
    override fun onLayout(
      oldAttributes: PrintAttributes?,
      newAttributes: PrintAttributes,
      cancellationSignal: CancellationSignal?,
      callback: LayoutResultCallback,
      extras: Bundle?
    ) {
      if (cancellationSignal?.isCanceled == true) {
        callback.onLayoutCancelled()
        return
      }
      val info =
        PrintDocumentInfo.Builder(name)
          .setContentType(PrintDocumentInfo.CONTENT_TYPE_DOCUMENT)
          .setPageCount(PrintDocumentInfo.PAGE_COUNT_UNKNOWN)
          .build()
      callback.onLayoutFinished(info, oldAttributes == null)
    }

    override fun onWrite(
      pages: Array<out PageRange>?,
      destination: ParcelFileDescriptor,
      cancellationSignal: CancellationSignal?,
      callback: WriteResultCallback
    ) {
      try {
        FileInputStream(file).use { input ->
          FileOutputStream(destination.fileDescriptor).use { output -> input.copyTo(output) }
        }
        if (cancellationSignal?.isCanceled == true) {
          callback.onWriteCancelled()
        } else {
          callback.onWriteFinished(arrayOf(PageRange.ALL_PAGES))
        }
      } catch (e: IOException) {
        Log.w(TAG, "could not hand the PDF over", e)
        callback.onWriteFailed(e.message)
      }
    }
  }
}
