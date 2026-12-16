// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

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

  /**
   * Writes [data] to the file [path] in the picked folder. With [recheck] (the sync), the folder's
   * copy must still be as [planned] listed it (null: no file there), else nothing is written and
   * the answer is the error `changed`.
   */
  fun write(
    context: Context,
    uriString: String,
    path: String,
    data: ByteArray,
    planned: TreeFolderPaths.FileState? = null,
    recheck: Boolean = false
  ): String =
    answer {
      val tree = Uri.parse(uriString)
      val (parentPath, name) = TreeFolderPaths.split(path)
      if (name.isEmpty()) throw FolderException("failed", "no name: $path")
      val parent = statEntry(context, tree, parentPath)
      if (parent == null || !parent.dir) throw FolderException("not-found", "no folder for $path")
      val existing = statEntry(context, tree, path)
      if (existing != null && existing.dir) throw FolderException("failed", "$path is a folder")
      if (recheck && !TreeFolderPaths.remoteMatchesPlanned(existing?.let { TreeFolderPaths.FileState(it.mtime, it.size) }, planned)) {
        throw FolderException("changed", "$path changed in the picked folder since the sync started; left as it is")
      }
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
   *
   * What both sides held after the last run is kept in an app-private snapshot (one per folder and
   * notebook, in `noBackupFilesDir/saf-sync/`), so a file deleted on one side since then is deleted
   * on the other too, unless it was edited there ([TreeFolderPaths.plan] decides, guarding against
   * mass deletions).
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
    var toLocal = 0
    var toTree = 0
    var deleted = 0
    return try {
      val tree = Uri.parse(treeUri)
      val remoteFiles = LinkedHashMap<String, Entry>()
      val remoteComplete = collectTree(context, tree, "", remoteFiles)

      val localFiles = LinkedHashMap<String, File>()
      val localComplete = collectLocal(localRoot, "", localFiles)

      val snapshotFile = snapshotFile(context, treeUri, localRoot)
      val previous = TreeFolderPaths.loadSnapshot(snapshotFile)
      val remoteStates = remoteFiles.mapValues { TreeFolderPaths.FileState(it.value.mtime, it.value.size) }
      val localStates = localFiles.mapValues { TreeFolderPaths.FileState(it.value.lastModified(), it.value.length()) }
      val plan = TreeFolderPaths.plan(previous, localStates, remoteStates, direction, remoteComplete && localComplete)

      val next = HashMap(plan.keep)
      fun keepPrevious(rel: String) {
        previous?.get(rel)?.let { next[rel] = it }
      }
      var firstError: String? = null
      fun fail(message: String, rel: String) {
        if (firstError == null) firstError = message
        keepPrevious(rel)
      }
      /** The folder's [rel], or null (the error noted) when it cannot be read. */
      fun readRemote(rel: String): ByteArray? =
        read(context, treeUri, rel, MAX_SYNC_FILE_BYTES).also {
          if (it == null) fail(TreeFolderPaths.parseError(lastErrorText.get()) ?: "cannot read $rel", rel)
        }
      fun changedLocally(rel: String) = "$rel changed in the notebook since the sync started; left as it is"
      /** Copies the folder's [rel] over the notebook's unless it changed since the listing. */
      fun pullBytes(rel: String, target: File, bytes: ByteArray) {
        val entry = remoteFiles.getValue(rel)
        if (TreeFolderPaths.applyLocalPull(target, localStates[rel], bytes) != TreeFolderPaths.Applied.DONE) {
          fail(changedLocally(rel), rel)
          return
        }
        if (entry.mtime > 0L) target.setLastModified(entry.mtime)
        next[rel] = TreeFolderPaths.SyncedFile(target.lastModified(), target.length(), entry.mtime, entry.size)
        toLocal++
      }
      fun pushFile(rel: String) {
        val file = localFiles.getValue(rel)
        // As the bytes about to be sent are: a later edit is pushed, and seen as one, next time.
        val local = TreeFolderPaths.FileState(file.lastModified(), file.length())
        ensureTreeDirs(context, treeUri, rel)
        val resultJson = write(context, treeUri, rel, file.readBytes(), remoteStates[rel], recheck = true)
        val pushError = TreeFolderPaths.parseError(resultJson)
        if (pushError != null) {
          fail("$rel: $pushError", rel)
        } else {
          val after = JSONObject(resultJson)
          next[rel] =
            TreeFolderPaths.SyncedFile(local.mtime, local.size, after.optLong("mtime", 0L), after.optLong("size", local.size))
          toTree++
        }
      }
      for (rel in plan.pull) {
        val target = JournalAppend.resolveInside(localRoot, rel)
        if (target == null) {
          fail("cannot write $rel", rel)
          continue
        }
        val bytes = readRemote(rel) ?: continue
        pullBytes(rel, target, bytes)
      }
      for (rel in plan.push) {
        if (localFiles.getValue(rel).length() > MAX_SYNC_FILE_BYTES) {
          keepPrevious(rel)
          continue
        }
        pushFile(rel)
      }
      // Both copies changed and neither is clearly newer: the one about to be replaced is kept
      // beside it first ("pull": the notebook's, otherwise the folder's), so no text is lost.
      val device = TreeFolderPaths.sanitizeDeviceName(android.os.Build.MODEL.orEmpty())
      val stamp = SimpleDateFormat("yyyyMMdd-HHmmss", Locale.ROOT).format(Date())
      val taken = HashSet<String>(localFiles.keys + remoteFiles.keys)
      for (rel in plan.conflicts) {
        val copy = TreeFolderPaths.conflictCopyPath(rel, device, stamp, taken)
        taken.add(copy)
        val localFile = localFiles.getValue(rel)
        if (direction == "pull") {
          val bytes = readRemote(rel) ?: continue
          val target = JournalAppend.resolveInside(localRoot, rel)
          val copyTarget = JournalAppend.resolveInside(localRoot, copy)
          if (target == null || copyTarget == null || copyTarget.exists()) {
            fail("cannot keep the notebook's copy of $rel", rel)
            continue
          }
          if (!TreeFolderPaths.fileMatchesPlanned(localFile, localStates[rel])) {
            fail(changedLocally(rel), rel)
            continue
          }
          TreeFolderPaths.writeAtomic(copyTarget, localFile.readBytes())
          toLocal++
          pullBytes(rel, target, bytes)
        } else {
          if (localFile.length() > MAX_SYNC_FILE_BYTES) {
            keepPrevious(rel)
            continue
          }
          val bytes = readRemote(rel) ?: continue
          if (direction == "push") {
            // Only the folder is written: the folder's copy stays there under the new name.
            val copyError = TreeFolderPaths.parseError(write(context, treeUri, copy, bytes, null, recheck = true))
            if (copyError != null) {
              fail("$copy: $copyError", rel)
              continue
            }
            toTree++
          } else {
            // The copy goes into the notebook now and to the folder on the next run.
            val copyTarget = JournalAppend.resolveInside(localRoot, copy)
            if (copyTarget == null || copyTarget.exists()) {
              fail("cannot keep the folder's copy of $rel", rel)
              continue
            }
            TreeFolderPaths.writeAtomic(copyTarget, bytes)
            toLocal++
          }
          pushFile(rel)
        }
      }
      for (rel in plan.deleteLocal) {
        val target = JournalAppend.resolveInside(localRoot, rel)
        when (if (target == null) TreeFolderPaths.Applied.FAILED else TreeFolderPaths.applyLocalDelete(target, localStates[rel])) {
          TreeFolderPaths.Applied.DONE -> deleted++
          TreeFolderPaths.Applied.CHANGED -> fail(changedLocally(rel), rel)
          TreeFolderPaths.Applied.FAILED -> fail("cannot delete $rel", rel)
        }
      }
      for (rel in plan.deleteRemote) {
        val deleteError = deleteInTree(context, tree, rel, remoteStates[rel])
        if (deleteError == null) {
          deleted++
        } else {
          if (firstError == null) firstError = "$rel: $deleteError"
          keepPrevious(rel)
        }
      }
      try {
        TreeFolderPaths.saveSnapshot(snapshotFile, next)
      } catch (e: Exception) {
        Log.w(TAG, "could not save the sync snapshot", e)
        if (firstError == null) firstError = "cannot save the sync state: ${e.message}"
      }
      SyncOutcome(toLocal, toTree, deleted, syncedAt, firstError ?: plan.heldReason)
    } catch (e: Exception) {
      Log.w(TAG, "SAF sync failed", e)
      SyncOutcome(toLocal, toTree, deleted, syncedAt, e.message ?: e.toString())
    }
  }

  private fun snapshotFile(context: Context, treeUri: String, localRoot: File): File {
    val local =
      try {
        localRoot.canonicalPath
      } catch (_: Exception) {
        localRoot.absolutePath
      }
    return File(context.noBackupFilesDir, "saf-sync/${TreeFolderPaths.snapshotKey(treeUri, local)}.json")
  }

  /**
   * Deletes the file [path] in the picked folder unless it changed since [planned] listed it; null
   * when it is gone, else the error.
   */
  private fun deleteInTree(context: Context, tree: Uri, path: String, planned: TreeFolderPaths.FileState?): String? =
    try {
      val entry = statEntry(context, tree, path)
      when {
        entry == null -> null
        entry.dir -> "is a folder"
        !TreeFolderPaths.remoteMatchesPlanned(TreeFolderPaths.FileState(entry.mtime, entry.size), planned) ->
          "changed in the picked folder since the sync started; left as it is"
        DocumentsContract.deleteDocument(context.contentResolver, DocumentsContract.buildDocumentUriUsingTree(tree, entry.id)) -> {
          forget(tree.toString(), path)
          null
        }
        else -> "the folder's app did not delete it"
      }
    } catch (e: Exception) {
      TreeFolderPaths.parseError(failure(e).toString())
    }

  /** Lists the files below [relDir] into [out]; false when a folder could not be listed. */
  private fun collectTree(context: Context, tree: Uri, relDir: String, out: MutableMap<String, Entry>): Boolean {
    val children = listChildren(context, tree, relDir) ?: return false
    var complete = true
    for (child in children) {
      if (child.name.startsWith(".brulion-tmp-") || child.name == ".git") continue
      val rel = TreeFolderPaths.join(relDir, child.name)
      if (child.dir) {
        if (!collectTree(context, tree, rel, out)) complete = false
      } else {
        out[rel] = child
      }
    }
    return complete
  }

  /** Lists the files below [dir] into [out]; false when a folder could not be listed. */
  private fun collectLocal(dir: File, relDir: String, out: MutableMap<String, File>): Boolean {
    val entries = dir.listFiles() ?: return false
    var complete = true
    for (child in entries) {
      if (child.name.startsWith(".brulion-tmp-") || child.name == ".git") continue
      val rel = TreeFolderPaths.join(relDir, child.name)
      if (child.isDirectory) {
        if (!collectLocal(child, rel, out)) complete = false
      } else if (child.isFile) {
        out[rel] = child
      }
    }
    return complete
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

/** Pure helpers of [TreeFolder] (tested on JVM in `AndroidHelpersUnitTest` and `TreeFolderPlanTest`). */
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
   * directory, falling back to direct write if the filesystem rejects overwrite renames. [stillOk]
   * is asked once the bytes are on disk, just before [target] is replaced: false leaves [target]
   * untouched and returns false.
   */
  fun writeAtomic(target: File, bytes: ByteArray, stillOk: () -> Boolean = { true }): Boolean {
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
      if (!stillOk()) return false
      if (!temp.renameTo(target)) {
        target.writeBytes(bytes)
      }
      return true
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

  /** Modification-time tolerance: FAT/exFAT cards keep times in 2 s steps. */
  const val MTIME_TOLERANCE_MS = 2000L

  /** Mass-deletion guard, as `brulion-sync`'s: a side loses more than this share of its files ... */
  const val MASS_DELETION_RATIO = 0.25

  /** ... and at least this many files ... */
  const val MASS_DELETION_MIN_FILES = 10

  /** ... or every file it has, at least this many (also: a side keeps none of the synced files). */
  const val EMPTY_SIDE_GUARD_MIN = 2

  private const val SNAPSHOT_VERSION = 1

  /** A file as one side lists it. */
  data class FileState(val mtime: Long, val size: Long)

  /** A file both sides held after the last run, as each side listed it. */
  data class SyncedFile(val localMtime: Long, val localSize: Long, val remoteMtime: Long, val remoteSize: Long)

  /**
   * What one run does: copy [pull] (folder -> local) and [push] (local -> folder), delete
   * [deleteLocal] and [deleteRemote]; [held] are deletions the guard kept back ([heldReason]).
   * [conflicts] changed on both sides into copies of different sizes whose modification times do not
   * tell which is newer: the copy that would be replaced is first kept beside it as a conflict copy
   * ([conflictCopyPath]). [keep] is the next snapshot of the files this run leaves as they are
   * (copies and deletions add or drop theirs once done).
   */
  data class SyncPlan(
    val pull: List<String>,
    val push: List<String>,
    val deleteLocal: List<String>,
    val deleteRemote: List<String>,
    val held: List<String>,
    val heldReason: String?,
    val keep: Map<String, SyncedFile>,
    val conflicts: List<String> = emptyList()
  )

  /** A relative path inside the notebook: no empty, `.` or `..` segment, no leading `/`. */
  fun safeRelative(rel: String): Boolean = rel.isNotEmpty() && rel.split('/').all { validName(it) }

  private fun changed(now: FileState, mtime: Long, size: Long): Boolean =
    now.size != size || kotlin.math.abs(now.mtime - mtime) > MTIME_TOLERANCE_MS

  /** What a recheck-and-apply step did. */
  enum class Applied { DONE, CHANGED, FAILED }

  /**
   * Whether the notebook's [file] is still as the sync's listing saw it ([planned]; null: no file
   * there). The app keeps autosaving while a sync runs, so this is asked right before the sync
   * deletes or replaces a file it judged unchanged.
   */
  fun fileMatchesPlanned(file: File, planned: FileState?): Boolean {
    if (planned == null) return !file.exists()
    return file.isFile && !changed(FileState(file.lastModified(), file.length()), planned.mtime, planned.size)
  }

  /**
   * Whether the picked folder's copy ([now], null: none) is still as the listing saw it
   * ([planned]). A provider that reports no modification time (0) is judged by size alone.
   */
  fun remoteMatchesPlanned(now: FileState?, planned: FileState?): Boolean {
    if (now == null || planned == null) return now == planned
    if (now.size != planned.size) return false
    if (now.mtime == 0L || planned.mtime == 0L) return true
    return kotlin.math.abs(now.mtime - planned.mtime) <= MTIME_TOLERANCE_MS
  }

  /**
   * Deletes the notebook's [target] only while it is still as listed ([planned]): an edit saved
   * since then is kept ([Applied.CHANGED]). A file already gone counts as deleted.
   */
  fun applyLocalDelete(target: File, planned: FileState?): Applied {
    if (!target.exists()) return Applied.DONE
    if (!fileMatchesPlanned(target, planned)) return Applied.CHANGED
    return if (target.delete() || !target.exists()) Applied.DONE else Applied.FAILED
  }

  /**
   * Replaces the notebook's [target] with the folder's [bytes] (atomically) only while it is still
   * as listed ([planned]; null: it must still not exist), checked before and again just before the
   * rename: an edit saved since the listing is kept ([Applied.CHANGED]).
   */
  fun applyLocalPull(target: File, planned: FileState?, bytes: ByteArray): Applied {
    if (!fileMatchesPlanned(target, planned)) return Applied.CHANGED
    return if (writeAtomic(target, bytes) { fileMatchesPlanned(target, planned) }) Applied.DONE else Applied.CHANGED
  }

  fun tripsMassDeletionGuard(deletions: Int, files: Int): Boolean {
    if (deletions <= 0) return false
    if (deletions >= files && deletions >= EMPTY_SIDE_GUARD_MIN) return true
    return deletions >= MASS_DELETION_MIN_FILES && deletions > files * MASS_DELETION_RATIO
  }

  /**
   * The three-way decision of a sync run. [previous] is what both sides held after the last run
   * (null on the first run: nothing is deleted then). A file gone from one side since then is
   * deleted on the other if it is unchanged there, otherwise the edit wins and it is copied back.
   * `"pull"` never deletes in the folder and `"push"` never deletes locally: the copy is restored
   * instead. Deletions are held when they trip the mass-deletion guard, when a side keeps none of
   * the synced files, or when a listing was not complete.
   */
  fun plan(
    previous: Map<String, SyncedFile>?,
    local: Map<String, FileState>,
    remote: Map<String, FileState>,
    direction: String,
    listingsComplete: Boolean = true
  ): SyncPlan {
    val pullOk = direction != "push"
    val pushOk = direction != "pull"
    val prev = previous.orEmpty().filterKeys { safeRelative(it) }
    val localSafe = local.filterKeys { safeRelative(it) }
    val remoteSafe = remote.filterKeys { safeRelative(it) }
    val pull = ArrayList<String>()
    val push = ArrayList<String>()
    val deleteLocal = ArrayList<String>()
    val deleteRemote = ArrayList<String>()
    val conflicts = ArrayList<String>()
    val keep = HashMap<String, SyncedFile>()
    for (rel in (localSafe.keys + remoteSafe.keys + prev.keys).toSortedSet()) {
      val l = localSafe[rel]
      val r = remoteSafe[rel]
      val p = prev[rel]
      when {
        l != null && r != null -> {
          val localChanged = p == null || changed(l, p.localMtime, p.localSize)
          val remoteChanged = p == null || changed(r, p.remoteMtime, p.remoteSize)
          // +1: the folder's copy goes to the notebook, -1: the other way, 0: they are the same,
          // 2: both changed into different copies and neither is clearly newer (a conflict).
          val wanted =
            when {
              !localChanged && !remoteChanged -> 0
              localChanged && !remoteChanged -> -1
              remoteChanged && !localChanged -> 1
              r.mtime > l.mtime + MTIME_TOLERANCE_MS -> 1
              l.mtime > r.mtime + MTIME_TOLERANCE_MS -> -1
              l.size != r.size -> 2
              else -> 0
            }
          when {
            wanted == 2 -> conflicts.add(rel)
            wanted == 1 && pullOk -> pull.add(rel)
            wanted == -1 && pushOk -> push.add(rel)
            wanted == 0 -> keep[rel] = SyncedFile(l.mtime, l.size, r.mtime, r.size)
            p != null -> keep[rel] = p
          }
        }
        l != null -> {
          val unchanged = p != null && !changed(l, p.localMtime, p.localSize)
          when {
            unchanged && pullOk -> deleteLocal.add(rel)
            pushOk -> push.add(rel)
            p != null -> keep[rel] = p
          }
        }
        r != null -> {
          val unchanged = p != null && !changed(r, p.remoteMtime, p.remoteSize)
          when {
            unchanged && pushOk -> deleteRemote.add(rel)
            pullOk -> pull.add(rel)
            p != null -> keep[rel] = p
          }
        }
      }
    }
    val heldReason =
      when {
        deleteLocal.isEmpty() && deleteRemote.isEmpty() -> null
        !listingsComplete -> "a folder could not be listed"
        deleteLocal.isNotEmpty() && prev.size >= EMPTY_SIDE_GUARD_MIN && prev.keys.none { it in remoteSafe } ->
          "none of the ${prev.size} files synced before are in the picked folder"
        deleteRemote.isNotEmpty() && prev.size >= EMPTY_SIDE_GUARD_MIN && prev.keys.none { it in localSafe } ->
          "none of the ${prev.size} files synced before are in the notebook"
        tripsMassDeletionGuard(deleteLocal.size, localSafe.size) ->
          "${deleteLocal.size} of ${localSafe.size} notebook files would be deleted"
        tripsMassDeletionGuard(deleteRemote.size, remoteSafe.size) ->
          "${deleteRemote.size} of ${remoteSafe.size} files in the picked folder would be deleted"
        else -> null
      }
    val held = ArrayList<String>()
    if (heldReason != null) {
      held.addAll((deleteLocal + deleteRemote).sorted())
      for (rel in held) keep[rel] = prev.getValue(rel)
      deleteLocal.clear()
      deleteRemote.clear()
    }
    return SyncPlan(
      pull,
      push,
      deleteLocal,
      deleteRemote,
      held,
      heldReason?.let { "deletions held: $it; nothing was deleted (${held.size} files)" },
      keep,
      conflicts
    )
  }

  /**
   * A device name usable inside a file name, as `brulion-sync`'s `sanitize_device_name`: letters,
   * digits, `_` and `-`; other runs become one `-`; at most 40 characters; "urzadzenie" when empty.
   */
  fun sanitizeDeviceName(device: String): String {
    val cleaned = StringBuilder()
    for (c in device) {
      if (Character.isLetterOrDigit(c) || c == '_' || c == '-') {
        if (c == '-' && cleaned.endsWith('-')) continue
        cleaned.append(c)
      } else if (!cleaned.endsWith('-')) {
        cleaned.append('-')
      }
    }
    var out = cleaned.toString().trim('-')
    if (out.length > 40) out = out.substring(0, if (Character.isHighSurrogate(out[39])) 39 else 40).trim('-')
    return out.ifEmpty { "urzadzenie" }
  }

  /**
   * "dir/Name.ext" -> "dir/Name.conflict-<device>-<stamp>.ext", as `brulion-sync`'s
   * `conflict_copy_path` (so the app lists it among the conflicts); `" 2"`, `" 3"`, ... before the
   * extension while the name is in [taken]. [stamp] is the local time as "yyyyMMdd-HHmmss".
   */
  fun conflictCopyPath(rel: String, device: String, stamp: String, taken: Set<String> = emptySet()): String {
    val slash = rel.lastIndexOf('/')
    val dot = rel.lastIndexOf('.')
    val split = if (dot > slash + 1) dot else rel.length
    val base = "${rel.substring(0, split)}.conflict-${sanitizeDeviceName(device)}-$stamp"
    val ext = rel.substring(split)
    var candidate = base + ext
    var n = 2
    while (candidate in taken) candidate = "$base ${n++}$ext"
    return candidate
  }

  /** The snapshot file's name for the folder [treeUri] synced with the notebook [localDir]. */
  fun snapshotKey(treeUri: String, localDir: String): String =
    java.security.MessageDigest.getInstance("SHA-256")
      .digest("$treeUri\n$localDir".toByteArray(Charsets.UTF_8))
      .joinToString("") { "%02x".format(it) }

  fun encodeSnapshot(files: Map<String, SyncedFile>): String {
    val entries = JSONObject()
    for ((rel, f) in files.toSortedMap()) {
      entries.put(rel, JSONObject().put("lm", f.localMtime).put("ls", f.localSize).put("rm", f.remoteMtime).put("rs", f.remoteSize))
    }
    return JSONObject().put("version", SNAPSHOT_VERSION).put("files", entries).toString()
  }

  /** The snapshot in [text]; null (a first run) when it is missing or not readable. */
  fun decodeSnapshot(text: String?): Map<String, SyncedFile>? {
    if (text.isNullOrBlank()) return null
    return try {
      val obj = JSONObject(text)
      if (obj.optInt("version", -1) != SNAPSHOT_VERSION) return null
      val entries = obj.getJSONObject("files")
      val out = HashMap<String, SyncedFile>()
      for (rel in entries.keys()) {
        val f = entries.getJSONObject(rel)
        val file = SyncedFile(f.getLong("lm"), f.getLong("ls"), f.getLong("rm"), f.getLong("rs"))
        if (safeRelative(rel)) out[rel] = file
      }
      out
    } catch (_: Exception) {
      null
    }
  }

  fun loadSnapshot(file: File): Map<String, SyncedFile>? =
    try {
      if (file.isFile) decodeSnapshot(file.readText(Charsets.UTF_8)) else null
    } catch (_: Exception) {
      null
    }

  /** Saves the snapshot atomically (sibling temp file + rename). */
  fun saveSnapshot(file: File, files: Map<String, SyncedFile>) {
    writeAtomic(file, encodeSnapshot(files).toByteArray(Charsets.UTF_8))
  }
}
