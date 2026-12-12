// Brulion — offline-first Markdown notes. SPDX-License-Identifier: AGPL-3.0-or-later

package io.github.januszbit.brulion.android

import android.content.Context
import android.content.Intent
import android.database.Cursor
import android.net.Uri
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import android.util.Log
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.io.FileNotFoundException
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.TimeZone

/**
 * Storage Access Framework (SAF) picked folder bridge (`ACTION_OPEN_DOCUMENT_TREE`) so Google Play
 * builds can sync notebooks with Syncthing/Nextcloud folders without `MANAGE_EXTERNAL_STORAGE`.
 */
internal object TreeFolder {
  private const val TAG = "BrulionTreeFolder"
  private const val FILE_MIME = "application/octet-stream"
  private const val MAX_SYNC_FILE_BYTES = 20L * 1024 * 1024

  private val COLUMNS =
    arrayOf(
      Document.COLUMN_DOCUMENT_ID,
      Document.COLUMN_DISPLAY_NAME,
      Document.COLUMN_MIME_TYPE,
      Document.COLUMN_SIZE,
      Document.COLUMN_LAST_MODIFIED
    )

  class FolderException(val code: String, message: String, cause: Throwable? = null) : Exception(message, cause)

  data class Entry(val id: String, val name: String, val dir: Boolean, val size: Long, val mtime: Long)

  data class SyncOutcome(
    val copiedToLocal: Int,
    val copiedToTree: Int,
    val deleted: Int,
    val syncedAt: String,
    val error: String? = null
  )

  private val lastErrorText = ThreadLocal<String>()

  private val ids =
    object : LinkedHashMap<String, String>(256, 0.75f, true) {
      override fun removeEldestEntry(eldest: MutableMap.MutableEntry<String, String>?) = size > 8192
    }

  fun take(context: Context, uriString: String): String =
    answer {
      val tree = Uri.parse(uriString)
      if (!DocumentsContract.isTreeUri(tree)) throw FolderException("failed", "not a folder: $uriString")
      val flags = Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION
      try {
        context.contentResolver.takePersistableUriPermission(tree, flags)
      } catch (e: SecurityException) {
        if (!hasAccess(context, uriString)) throw FolderException("not-allowed", "no lasting access to $uriString", e)
      }
      val root = rootEntry(context, tree)
      if (!root.dir) throw FolderException("failed", "not a folder: $uriString")
      val rootId = DocumentsContract.getTreeDocumentId(tree)
      JSONObject()
        .put("uri", uriString)
        .put("name", root.name)
        .put("where", if (tree.authority == TreeFolderPaths.EXTERNAL_STORAGE) rootId else "")
    }

  fun release(context: Context, uriString: String) {
    val flags = Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION
    for (grant in grantsOf(context, uriString)) {
      try {
        context.contentResolver.releasePersistableUriPermission(grant, flags)
      } catch (e: Exception) {
        Log.i(TAG, "release: $e")
      }
    }
    synchronized(ids) { ids.keys.removeAll { it.startsWith(uriString + "\n") } }
  }

  fun hasAccess(context: Context, uriString: String): Boolean =
    context.contentResolver.persistedUriPermissions.any {
      it.isReadPermission && it.isWritePermission && sameTree(it.uri, uriString)
    }

  private fun grantsOf(context: Context, uriString: String): List<Uri> =
    context.contentResolver.persistedUriPermissions.map { it.uri }.filter { sameTree(it, uriString) }

  private fun sameTree(uri: Uri, uriString: String): Boolean {
    if (uri.toString() == uriString) return true
    val other = Uri.parse(uriString)
    if (uri.authority != other.authority || !DocumentsContract.isTreeUri(uri) || !DocumentsContract.isTreeUri(other)) {
      return false
    }
    return try {
      DocumentsContract.getTreeDocumentId(uri) == DocumentsContract.getTreeDocumentId(other)
    } catch (_: Exception) {
      false
    }
  }

  fun stat(context: Context, uriString: String, path: String): String =
    answer {
      val entry = statEntry(context, Uri.parse(uriString), path)
      if (entry == null) JSONObject().put("exists", false) else entryJson(entry).put("exists", true)
    }

  fun list(context: Context, uriString: String, path: String): String =
    answer {
      val children =
        listChildren(context, Uri.parse(uriString), path) ?: throw FolderException("not-found", "no folder $path")
      val entries = JSONArray()
      for (child in children) entries.put(entryJson(child).put("name", child.name))
      JSONObject().put("entries", entries)
    }

  fun read(context: Context, uriString: String, path: String, maxBytes: Long): ByteArray? =
    try {
      val tree = Uri.parse(uriString)
      val entry = statEntry(context, tree, path) ?: throw FolderException("not-found", "no file $path")
      if (entry.dir) throw FolderException("failed", "$path is a folder")
      if (entry.size > maxBytes) throw FolderException("failed", "$path: ${entry.size} bytes, more than $maxBytes")
      val uri = DocumentsContract.buildDocumentUriUsingTree(tree, entry.id)
      val stream = context.contentResolver.openInputStream(uri) ?: throw FolderException("failed", "cannot open $path")
      stream.use {
        val bytes = TreeFolderPaths.readAtMost(it, maxBytes) ?: throw FolderException("failed", "$path grew past $maxBytes bytes")
        lastErrorText.remove()
        bytes
      }
    } catch (e: Exception) {
      lastErrorText.set(failure(e).toString())
      null
    }

  fun write(context: Context, uriString: String, path: String, data: ByteArray): String =
    answer {
      val tree = Uri.parse(uriString)
      val (parentPath, name) = TreeFolderPaths.split(path)
      if (name.isEmpty()) throw FolderException("failed", "no name: $path")
      val parent = statEntry(context, tree, parentPath)
      if (parent == null || !parent.dir) throw FolderException("not-found", "no folder for $path")
      val existing = statEntry(context, tree, path)
      if (existing != null && existing.dir) throw FolderException("failed", "$path is a folder")
      val uri =
        if (existing != null) {
          DocumentsContract.buildDocumentUriUsingTree(tree, existing.id)
        } else {
          create(context, tree, parent, path, name, FILE_MIME)
        }
      val stream =
        context.contentResolver.openOutputStream(uri, if (existing != null) "wt" else "w")
          ?: throw FolderException("failed", "cannot write $path")
      stream.use {
        it.write(data)
        it.flush()
      }
      val after = statEntry(context, tree, path) ?: throw FolderException("failed", "$path gone right after it was written")
      entryJson(after).put("exists", true)
    }

  fun makeFolder(context: Context, uriString: String, path: String): String =
    answer {
      val tree = Uri.parse(uriString)
      if (path.isEmpty()) {
        if (statEntry(context, tree, "") != null) throw FolderException("exists", "the folder exists")
        throw FolderException("not-allowed", "the picked folder is gone: pick it again")
      }
      val (parentPath, name) = TreeFolderPaths.split(path)
      val parent = statEntry(context, tree, parentPath)
      if (parent == null || !parent.dir) throw FolderException("not-found", "no folder for $path")
      if (statEntry(context, tree, path) != null) throw FolderException("exists", "$path exists")
      create(context, tree, parent, path, name, Document.MIME_TYPE_DIR)
      JSONObject()
    }

  /**
   * Synchronises files between a SAF document tree ([treeUri]) and the local vault folder
   * ([localDir]). `direction`: `"both"` (default), `"pull"` (tree -> local), or `"push"` (local -> tree).
   */
  fun syncFolder(context: Context, treeUri: String, localDir: String, direction: String = "both"): SyncOutcome {
    val syncedAt = isoNow()
    val localRoot = File(localDir)
    if (!localRoot.exists() && !localRoot.mkdirs()) {
      return SyncOutcome(0, 0, 0, syncedAt, "cannot create local directory")
    }
    if (!hasAccess(context, treeUri)) {
      return SyncOutcome(0, 0, 0, syncedAt, "not-allowed")
    }
    val pull = direction != "push"
    val push = direction != "pull"
    var toLocal = 0
    var toTree = 0
    return try {
      val tree = Uri.parse(treeUri)
      val remoteFiles = LinkedHashMap<String, Entry>()
      collectTree(context, tree, "", remoteFiles)

      val localFiles = LinkedHashMap<String, File>()
      collectLocal(localRoot, "", localFiles)

      val pulledPaths = HashSet<String>()
      var firstError: String? = null
      if (pull) {
        for ((rel, entry) in remoteFiles) {
          val local = localFiles[rel]
          if (local == null || entry.mtime > local.lastModified() + 2000L) {
            val bytes = read(context, treeUri, rel, MAX_SYNC_FILE_BYTES)
            if (bytes == null) {
              if (firstError == null) {
                firstError = TreeFolderPaths.parseError(lastErrorText.get()) ?: "cannot read $rel"
              }
              continue
            }
            val target = JournalAppend.resolveInside(localRoot, rel) ?: continue
            target.parentFile?.mkdirs()
            TreeFolderPaths.writeAtomic(target, bytes)
            if (entry.mtime > 0L) target.setLastModified(entry.mtime)
            pulledPaths.add(rel)
            toLocal++
          }
        }
      }
      if (push) {
        for ((rel, file) in localFiles) {
          if (file.length() > MAX_SYNC_FILE_BYTES) continue
          val remote = remoteFiles[rel]
          if (TreeFolderPaths.shouldPush(rel, pulledPaths, file.lastModified(), remote?.mtime)) {
            ensureTreeDirs(context, treeUri, rel)
            val resultJson = write(context, treeUri, rel, file.readBytes())
            val pushError = TreeFolderPaths.parseError(resultJson)
            if (pushError != null) {
              if (firstError == null) firstError = "$rel: $pushError"
            } else {
              toTree++
            }
          }
        }
      }
      SyncOutcome(toLocal, toTree, 0, syncedAt, firstError)
    } catch (e: Exception) {
      Log.w(TAG, "SAF sync failed", e)
      SyncOutcome(toLocal, toTree, 0, syncedAt, e.message ?: e.toString())
    }
  }

  private fun collectTree(context: Context, tree: Uri, relDir: String, out: MutableMap<String, Entry>) {
    val children = listChildren(context, tree, relDir) ?: return
    for (child in children) {
      if (child.name.startsWith(".brulion-tmp-") || child.name == ".git") continue
      val rel = TreeFolderPaths.join(relDir, child.name)
      if (child.dir) {
        collectTree(context, tree, rel, out)
      } else {
        out[rel] = child
      }
    }
  }

  private fun collectLocal(dir: File, relDir: String, out: MutableMap<String, File>) {
    val entries = dir.listFiles() ?: return
    for (child in entries) {
      if (child.name.startsWith(".brulion-tmp-") || child.name == ".git") continue
      val rel = TreeFolderPaths.join(relDir, child.name)
      if (child.isDirectory) {
        collectLocal(child, rel, out)
      } else if (child.isFile) {
        out[rel] = child
      }
    }
  }

  private fun ensureTreeDirs(context: Context, treeUri: String, relFile: String) {
    val (parentPath, _) = TreeFolderPaths.split(relFile)
    if (parentPath.isEmpty()) return
    var current = ""
    for (segment in parentPath.split('/')) {
      current = TreeFolderPaths.join(current, segment)
      makeFolder(context, treeUri, current)
    }
  }

  private fun isoNow(): String {
    val fmt = SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ss'Z'", Locale.US)
    fmt.timeZone = TimeZone.getTimeZone("UTC")
    return fmt.format(Date())
  }

  private inline fun answer(block: () -> JSONObject): String =
    try {
      block().toString()
    } catch (e: Exception) {
      failure(e).toString()
    }

  private fun failure(e: Exception): JSONObject {
    val code =
      when (e) {
        is FolderException -> e.code
        is SecurityException -> "not-allowed"
        else -> "failed"
      }
    if (code != "not-found" && code != "exists") Log.w(TAG, "$code: ${e.message}", e)
    return JSONObject().put("error", code).put("message", e.message ?: e.toString())
  }

  private fun entryJson(entry: Entry): JSONObject =
    JSONObject().put("dir", entry.dir).put("size", entry.size).put("mtime", entry.mtime)

  private fun rootEntry(context: Context, tree: Uri): Entry {
    val rootId = DocumentsContract.getTreeDocumentId(tree)
    return try {
      queryOne(context, DocumentsContract.buildDocumentUriUsingTree(tree, rootId))
        ?: throw FolderException("unavailable", "the folder's app does not answer for $tree")
    } catch (e: FolderException) {
      throw e
    } catch (e: SecurityException) {
      throw FolderException("not-allowed", "no access to the folder any more: $e", e)
    } catch (e: Exception) {
      throw FolderException("unavailable", "the folder cannot be reached: $e", e)
    }
  }

  private fun statEntry(context: Context, tree: Uri, path: String): Entry? {
    if (path.isEmpty()) return rootEntry(context, tree)
    val key = tree.toString()
    val id = idFor(context, tree, path) ?: return null
    try {
      val entry = queryOne(context, DocumentsContract.buildDocumentUriUsingTree(tree, id))
      if (entry != null) return entry
    } catch (e: SecurityException) {
      throw FolderException("not-allowed", "no access to $path: $e", e)
    } catch (e: Exception) {
      Log.d(TAG, "stat $path: $e")
    }
    forget(key, path)
    val (parentPath, name) = TreeFolderPaths.split(path)
    val siblings = listChildren(context, tree, parentPath) ?: return null
    val found = TreeFolderPaths.find(siblings.map { it.name }, name) ?: return null
    val entry = siblings.first { it.name == found }
    remember(key, path, entry.id)
    return entry
  }

  private fun listChildren(context: Context, tree: Uri, path: String): List<Entry>? {
    val key = tree.toString()
    val id = idFor(context, tree, path) ?: return null
    val children =
      try {
        queryChildren(context, tree, id)
      } catch (e: SecurityException) {
        throw FolderException("not-allowed", "no access to the folder any more: $e", e)
      } catch (e: Exception) {
        if (path.isEmpty()) throw FolderException("unavailable", "the folder cannot be read: $e", e)
        null
      }
    if (children != null) {
      for (child in children) remember(key, TreeFolderPaths.join(path, child.name), child.id)
      return children
    }
    forget(key, path)
    val entry = statEntry(context, tree, path) ?: return null
    if (!entry.dir) return null
    return try {
      queryChildren(context, tree, entry.id)
    } catch (e: Exception) {
      throw FolderException("failed", "cannot list $path: $e", e)
    }
  }

  private fun idFor(context: Context, tree: Uri, path: String): String? {
    val rootId = DocumentsContract.getTreeDocumentId(tree)
    if (path.isEmpty()) return rootId
    if (tree.authority == TreeFolderPaths.EXTERNAL_STORAGE) return TreeFolderPaths.externalId(rootId, path)
    val key = tree.toString()
    synchronized(ids) { ids["$key\n$path"] }?.let { return it }
    var folderId = rootId
    var folderPath = ""
    for (segment in path.split('/')) {
      val children =
        try {
          queryChildren(context, tree, folderId)
        } catch (e: SecurityException) {
          throw FolderException("not-allowed", "no access to the folder any more: $e", e)
        } catch (e: Exception) {
          throw FolderException("failed", "cannot list ${folderPath.ifEmpty { "the folder" }}: $e", e)
        }
      for (child in children) remember(key, TreeFolderPaths.join(folderPath, child.name), child.id)
      val found = TreeFolderPaths.find(children.map { it.name }, segment) ?: return null
      val child = children.first { it.name == found }
      folderPath = TreeFolderPaths.join(folderPath, segment)
      folderId = child.id
      if (folderPath != path && !child.dir) return null
    }
    return folderId
  }

  private fun create(context: Context, tree: Uri, parent: Entry, path: String, name: String, mime: String): Uri {
    val parentUri = DocumentsContract.buildDocumentUriUsingTree(tree, parent.id)
    val created =
      DocumentsContract.createDocument(context.contentResolver, parentUri, mime, name)
        ?: throw FolderException("failed", "the folder's app did not create $path")
    val entry = queryOne(context, created)
    if (entry == null || entry.name != name) {
      try {
        DocumentsContract.deleteDocument(context.contentResolver, created)
      } catch (e: Exception) {
        Log.w(TAG, "could not delete misnamed $created", e)
      }
      throw FolderException("failed", "the folder's app named $path \"${entry?.name}\"")
    }
    remember(tree.toString(), path, entry.id)
    return created
  }

  private fun queryOne(context: Context, uri: Uri): Entry? =
    context.contentResolver.query(uri, COLUMNS, null, null, null)?.use { cursor ->
      if (cursor.moveToFirst()) entryOf(cursor) else null
    }

  private fun queryChildren(context: Context, tree: Uri, folderId: String): List<Entry> {
    val uri = DocumentsContract.buildChildDocumentsUriUsingTree(tree, folderId)
    val cursor =
      context.contentResolver.query(uri, COLUMNS, null, null, null)
        ?: throw FileNotFoundException("no answer listing $folderId")
    return cursor.use {
      val out = ArrayList<Entry>(it.count.coerceAtLeast(0))
      while (it.moveToNext()) entryOf(it)?.let { entry -> out.add(entry) }
      out
    }
  }

  private fun entryOf(cursor: Cursor): Entry? {
    val id = text(cursor, Document.COLUMN_DOCUMENT_ID) ?: return null
    val name = text(cursor, Document.COLUMN_DISPLAY_NAME) ?: return null
    if (!TreeFolderPaths.validName(name)) return null
    val dir = text(cursor, Document.COLUMN_MIME_TYPE) == Document.MIME_TYPE_DIR
    return Entry(id, name, dir, if (dir) 0 else number(cursor, Document.COLUMN_SIZE), number(cursor, Document.COLUMN_LAST_MODIFIED))
  }

  private fun text(cursor: Cursor, column: String): String? {
    val index = cursor.getColumnIndex(column)
    return if (index < 0 || cursor.isNull(index)) null else cursor.getString(index)
  }

  private fun number(cursor: Cursor, column: String): Long {
    val index = cursor.getColumnIndex(column)
    return if (index < 0 || cursor.isNull(index)) 0L else cursor.getLong(index)
  }

  private fun remember(key: String, path: String, id: String) {
    synchronized(ids) { ids["$key\n$path"] = id }
  }

  private fun forget(key: String, path: String) {
    val exact = "$key\n$path"
    val below = "$exact/"
    synchronized(ids) { ids.keys.removeAll { it == exact || it.startsWith(below) } }
  }
}

/** Pure path helpers of [TreeFolder] (tested on JVM in `TreeFolderPathsTest`). */
internal object TreeFolderPaths {
  const val EXTERNAL_STORAGE = "com.android.externalstorage.documents"

  fun split(path: String): Pair<String, String> {
    val slash = path.lastIndexOf('/')
    return if (slash < 0) Pair("", path) else Pair(path.substring(0, slash), path.substring(slash + 1))
  }

  fun join(folder: String, name: String): String = if (folder.isEmpty()) name else "$folder/$name"

  fun externalId(rootId: String, path: String): String =
    if (path.isEmpty()) rootId else if (rootId.endsWith(":") || rootId.endsWith("/")) rootId + path else "$rootId/$path"

  fun validName(name: String): Boolean = name.isNotEmpty() && name != "." && name != ".." && '/' !in name && '\u0000' !in name

  fun find(names: List<String>, wanted: String): String? {
    names.firstOrNull { it == wanted }?.let { return it }
    val composed = java.text.Normalizer.normalize(wanted, java.text.Normalizer.Form.NFC)
    names.firstOrNull { java.text.Normalizer.normalize(it, java.text.Normalizer.Form.NFC) == composed }?.let { return it }
    return names.firstOrNull { it.equals(wanted, ignoreCase = true) }
  }

  fun readAtMost(stream: java.io.InputStream, maxBytes: Long): ByteArray? {
    val out = java.io.ByteArrayOutputStream()
    val buffer = ByteArray(64 * 1024)
    var total = 0L
    while (true) {
      val read = stream.read(buffer)
      if (read < 0) break
      total += read
      if (total > maxBytes) return null
      out.write(buffer, 0, read)
    }
    return out.toByteArray()
  }

  /**
   * Atomically writes [bytes] to [target] via a sibling `.brulion-tmp-*.tmp` file in the same
   * directory, falling back to direct write if the filesystem rejects overwrite renames.
   */
  fun writeAtomic(target: File, bytes: ByteArray) {
    val parent = target.parentFile ?: target.absoluteFile.parentFile
    if (parent != null && !parent.exists()) parent.mkdirs()
    val temp = File(parent, ".brulion-tmp-${java.util.UUID.randomUUID()}.tmp")
    try {
      java.io.FileOutputStream(temp).use { out ->
        out.write(bytes)
        try {
          out.fd.sync()
        } catch (_: java.io.SyncFailedException) {
          // Some FUSE/virtual filesystems do not support fsync.
        }
      }
      if (!temp.renameTo(target)) {
        target.writeBytes(bytes)
      }
    } finally {
      if (temp.exists()) temp.delete()
    }
  }

  fun parseError(resultJson: String?): String? {
    if (resultJson.isNullOrBlank()) return null
    return try {
      val obj = JSONObject(resultJson)
      if (!obj.has("error")) return null
      val code = obj.optString("error", "").trim()
      if (code.isEmpty()) return null
      val message = obj.optString("message", "").trim()
      if (message.isNotEmpty() && message != code) "$code: $message" else code
    } catch (_: Exception) {
      null
    }
  }

  fun shouldPush(rel: String, pulledPaths: Set<String>, localMtime: Long, remoteMtime: Long?): Boolean {
    if (rel in pulledPaths) return false
    return remoteMtime == null || localMtime > remoteMtime + 2000L
  }
}
