// Brulion — offline-first Markdown notes. SPDX-License-Identifier: AGPL-3.0-or-later

package io.github.januszbit.brulion.android

import android.content.Context
import android.database.Cursor
import android.net.Uri
import android.provider.DocumentsContract
import android.provider.OpenableColumns
import android.util.Log
import org.json.JSONArray
import org.json.JSONObject

/**
 * Storage Access Framework document inspection and recursive listing helpers.
 */
internal object Documents {
  private const val TAG = "BrulionDocuments"

  private val CHILD_COLUMNS =
    arrayOf(
      DocumentsContract.Document.COLUMN_DOCUMENT_ID,
      DocumentsContract.Document.COLUMN_DISPLAY_NAME,
      DocumentsContract.Document.COLUMN_MIME_TYPE,
      DocumentsContract.Document.COLUMN_SIZE,
      DocumentsContract.Document.COLUMN_FLAGS
    )

  fun info(context: Context, uriString: String): String {
    return try {
      val uri = documentUri(context, Uri.parse(uriString))
      val resolver = context.contentResolver
      resolver.query(uri, null, null, null, null).use { cursor ->
        if (cursor == null || !cursor.moveToFirst()) {
          return failure("not found: $uriString", null)
        }
        val mime = string(cursor, DocumentsContract.Document.COLUMN_MIME_TYPE) ?: resolver.getType(uri)
        entry(uri, cursor, mime).toString()
      }
    } catch (e: Exception) {
      failure("documentInfo failed: $e", e)
    }
  }

  fun list(context: Context, uriString: String): String {
    return try {
      val folder = documentUri(context, Uri.parse(uriString))
      val childrenUri =
        DocumentsContract.buildChildDocumentsUriUsingTree(folder, DocumentsContract.getDocumentId(folder))
      val documents = JSONArray()
      context.contentResolver.query(childrenUri, CHILD_COLUMNS, null, null, null).use { cursor ->
        if (cursor == null) {
          return failure("cannot list: $uriString", null)
        }
        if (column(cursor, DocumentsContract.Document.COLUMN_DOCUMENT_ID) == null) {
          return failure("no document ids: $uriString", null)
        }
        while (cursor.moveToNext()) {
          val id = string(cursor, DocumentsContract.Document.COLUMN_DOCUMENT_ID)
          if (id.isNullOrEmpty()) continue
          val child = DocumentsContract.buildDocumentUriUsingTree(folder, id)
          documents.put(entry(child, cursor, string(cursor, DocumentsContract.Document.COLUMN_MIME_TYPE)))
        }
      }
      JSONObject().put("documents", documents).toString()
    } catch (e: Exception) {
      failure("listDocuments failed: $e", e)
    }
  }

  private fun documentUri(context: Context, uri: Uri): Uri =
    if (DocumentsContract.isTreeUri(uri) && !DocumentsContract.isDocumentUri(context, uri)) {
      DocumentsContract.buildDocumentUriUsingTree(uri, DocumentsContract.getTreeDocumentId(uri))
    } else {
      uri
    }

  private fun entry(uri: Uri, cursor: Cursor, mime: String?): JSONObject {
    val name = string(cursor, OpenableColumns.DISPLAY_NAME) ?: uri.lastPathSegment ?: ""
    val size = column(cursor, OpenableColumns.SIZE)?.let { if (cursor.isNull(it)) null else cursor.getLong(it) } ?: -1L
    val flags =
      column(cursor, DocumentsContract.Document.COLUMN_FLAGS)?.let { if (cursor.isNull(it)) null else cursor.getInt(it) }
        ?: 0
    return JSONObject()
      .put("uri", uri.toString())
      .put("name", name)
      .put("dir", mime == DocumentsContract.Document.MIME_TYPE_DIR)
      .put("size", size)
      .put("virtual", (flags and DocumentsContract.Document.FLAG_VIRTUAL_DOCUMENT) != 0)
  }

  private fun column(cursor: Cursor, name: String): Int? = cursor.getColumnIndex(name).takeIf { it >= 0 }

  private fun string(cursor: Cursor, name: String): String? =
    column(cursor, name)?.let { if (cursor.isNull(it)) null else cursor.getString(it) }

  private fun failure(message: String, e: Exception?): String {
    if (e != null) Log.w(TAG, message, e) else Log.w(TAG, message)
    return JSONObject().put("error", message).toString()
  }
}
