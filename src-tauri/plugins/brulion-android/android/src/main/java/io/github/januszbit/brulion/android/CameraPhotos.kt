// Brulion — offline-first Markdown notes. SPDX-License-Identifier: AGPL-3.0-or-later

package io.github.januszbit.brulion.android

import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject

internal data class PhotoRecord(val file: String, val notebook: String, val purpose: String, val started: Long) {
  fun toJson(): JSONObject =
    JSONObject().put("file", file).put("notebook", notebook).put("purpose", purpose).put("started", started)

  companion object {
    fun fromJson(json: JSONObject?): PhotoRecord? {
      val file = json?.optString("file", "") ?: return null
      if (file.isEmpty()) return null
      return PhotoRecord(file, json.optString("notebook", ""), json.optString("purpose", ""), json.optLong("started", 0L))
    }
  }
}

/**
 * Pure persistence state machine for camera photo captures surviving process death.
 */
internal data class CameraPhotos(val pending: PhotoRecord? = null, val taken: List<PhotoRecord> = emptyList()) {
  data class Change(val photos: CameraPhotos, val gone: List<String> = emptyList())
  data class Answer(val photos: CameraPhotos, val kept: PhotoRecord?, val purpose: String, val gone: List<String>)

  fun begin(record: PhotoRecord): Change = Change(copy(pending = record), listOfNotNull(pending?.file))

  fun answer(ok: Boolean, bytes: (String) -> Long): Answer {
    val photo = pending ?: return Answer(this, null, "", emptyList())
    if (!ok || bytes(photo.file) <= 0) return Answer(copy(pending = null), null, photo.purpose, listOf(photo.file))
    val all = taken.filter { it.file != photo.file } + photo
    val kept = all.takeLast(MAX_TAKEN)
    return Answer(CameraPhotos(null, kept), photo, photo.purpose, (all - kept.toSet()).map { it.file })
  }

  fun handOut(notebook: String): Pair<List<PhotoRecord>, CameraPhotos> {
    val (out, kept) = taken.partition { it.notebook.isEmpty() || it.notebook == notebook }
    return out to copy(taken = kept)
  }

  fun expire(now: Long): Change {
    val stalePending = pending?.takeIf { now - it.started > PENDING_MS }
    val (old, fresh) = taken.partition { now - it.started > TAKEN_MS }
    return Change(
      CameraPhotos(if (stalePending != null) null else pending, fresh),
      listOfNotNull(stalePending?.file) + old.map { it.file }
    )
  }

  fun files(): Set<String> = (listOfNotNull(pending?.file) + taken.map { it.file }).toSet()

  fun toJson(): String {
    val json = JSONObject().put("taken", JSONArray().apply { taken.forEach { put(it.toJson()) } })
    pending?.let { json.put("pending", it.toJson()) }
    return json.toString()
  }

  companion object {
    const val PENDING_MS = 86_400_000L
    const val TAKEN_MS = 30L * 86_400_000L
    const val MAX_TAKEN = 20

    fun parse(raw: String?): CameraPhotos {
      if (raw.isNullOrEmpty()) return CameraPhotos()
      return try {
        val json = JSONObject(raw)
        val taken = json.optJSONArray("taken")
        CameraPhotos(
          PhotoRecord.fromJson(json.optJSONObject("pending")),
          (0 until (taken?.length() ?: 0)).mapNotNull { PhotoRecord.fromJson(taken?.optJSONObject(it)) }
        )
      } catch (_: JSONException) {
        CameraPhotos()
      }
    }

    fun strays(files: Map<String, Long>, photos: CameraPhotos, now: Long): List<String> {
      val named = photos.files()
      return files.filter { (path, changed) -> path !in named && now - changed > PENDING_MS }.keys.sorted()
    }
  }
}
