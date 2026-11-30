// The platform's media player for Atrament (Platform::openMedia, docs/ATRAMENT.md "M5: Qt Quick
// out"): android.media.MediaPlayer on the main thread; a video's frames through an ImageReader's
// surface (RGBA_8888) on a thread of its own, handed to the native side only while wanted. The
// native player is known by an id: once it is gone, what still comes for it is dropped there.
package io.github.januszbit.atrament

import android.content.Context
import android.graphics.PixelFormat
import android.media.ImageReader
import android.media.MediaMetadataRetriever
import android.media.MediaPlayer
import android.net.Uri
import android.os.Handler
import android.os.HandlerThread
import java.io.File

class AtramentMedia(private val context: Context, private val id: Long, source: String) {
    companion object {
        // MediaPlayer::State's values.
        const val LOADING = 0
        const val READY = 1
        const val PLAYING = 2
        const val BUFFERING = 3
        const val PAUSED = 4
        const val ENDED = 5
        const val FAILED = 6

        fun uriOf(source: String): Uri =
            if (source.contains("://")) Uri.parse(source) else Uri.fromFile(File(source))

        // The card's information, on the caller's (a worker) thread: [duration ms, has video,
        // width, height]; the poster through nativeMediaProbed's bitmap.
        @JvmStatic
        fun probe(context: Context, source: String): Array<Any?>? = try {
            val r = MediaMetadataRetriever()
            r.setDataSource(context, uriOf(source))
            val duration = r.extractMetadata(MediaMetadataRetriever.METADATA_KEY_DURATION)?.toLongOrNull() ?: 0L
            val hasVideo = r.extractMetadata(MediaMetadataRetriever.METADATA_KEY_HAS_VIDEO) == "yes"
            val w = r.extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_WIDTH)?.toIntOrNull() ?: 0
            val h = r.extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_HEIGHT)?.toIntOrNull() ?: 0
            val poster = if (hasVideo) r.getFrameAtTime(0) else null
            r.release()
            arrayOf(duration, hasVideo, w, h, poster)
        } catch (_: Exception) {
            null
        }
    }

    private val player = MediaPlayer()
    private var state = LOADING
    private var error = ""
    private var reader: ImageReader? = null
    private var frames: HandlerThread? = null
    @Volatile private var framesWanted = false

    init {
        player.setOnPreparedListener { set(if (state == PLAYING) PLAYING else READY) }
        player.setOnCompletionListener { set(ENDED) }
        player.setOnErrorListener { _, what, extra -> error = "MediaPlayer error $what/$extra"; set(FAILED); true }
        player.setOnInfoListener { _, what, _ ->
            when (what) {
                MediaPlayer.MEDIA_INFO_BUFFERING_START -> set(BUFFERING)
                MediaPlayer.MEDIA_INFO_BUFFERING_END -> set(if (player.isPlaying) PLAYING else PAUSED)
            }
            false
        }
        player.setOnVideoSizeChangedListener { _, w, h -> if (w > 0 && h > 0) useReader(w, h) }
        try {
            player.setDataSource(context, uriOf(source))
            player.prepareAsync()
        } catch (e: Exception) {
            error = e.toString()
            set(FAILED)
        }
    }

    private fun set(s: Int) {
        state = s
        nativeMediaState(id)
    }

    // A video's frames into an ImageReader of its size, read on their own thread.
    private fun useReader(w: Int, h: Int) {
        if (reader?.width == w && reader?.height == h) return
        reader?.close()
        if (frames == null) frames = HandlerThread("atrament-media").apply { start() }
        val r = ImageReader.newInstance(w, h, PixelFormat.RGBA_8888, 3)
        r.setOnImageAvailableListener({ ir ->
            val image = ir.acquireLatestImage() ?: return@setOnImageAvailableListener
            if (framesWanted) {
                val plane = image.planes[0]
                nativeMediaFrame(id, plane.buffer, image.width, image.height, plane.rowStride)
            }
            image.close()
        }, Handler(frames!!.looper))
        player.setSurface(r.surface)
        reader = r
    }

    fun state(): Int = state
    fun error(): String = error
    fun play() {
        if (state == FAILED) return
        if (state == LOADING) { state = PLAYING; return } // (prepared: playing)
        player.start()
        set(PLAYING)
    }
    fun pause() {
        if (state != PLAYING && state != BUFFERING) return
        player.pause()
        set(PAUSED)
    }
    fun seek(ms: Long) = try { player.seekTo(ms, MediaPlayer.SEEK_PREVIOUS_SYNC) } catch (_: IllegalStateException) {}
    // (At its end where its end is: MediaPlayer tells 0 there on some devices.)
    fun position(): Long = if (state == ENDED) duration() else
        try { player.currentPosition.toLong() } catch (_: IllegalStateException) { 0L }
    fun duration(): Long = try { player.duration.toLong().coerceAtLeast(0L) } catch (_: IllegalStateException) { 0L }
    fun setVolume(v: Float) = player.setVolume(v, v)
    fun setRate(rate: Float) {
        try {
            player.playbackParams = player.playbackParams.setSpeed(rate)
            if (state != PLAYING) player.pause() // (a speed set starts playing)
        } catch (_: Exception) {
        }
    }
    fun setFramesWanted(wanted: Boolean) { framesWanted = wanted }
    fun videoWidth(): Int = try { player.videoWidth } catch (_: IllegalStateException) { 0 }
    fun videoHeight(): Int = try { player.videoHeight } catch (_: IllegalStateException) { 0 }

    // The native player is gone: no listener calls back any more.
    fun release() {
        player.setOnPreparedListener(null)
        player.setOnCompletionListener(null)
        player.setOnErrorListener(null)
        player.setOnInfoListener(null)
        player.setOnVideoSizeChangedListener(null)
        reader?.setOnImageAvailableListener(null, null)
        player.release()
        reader?.close()
        frames?.quitSafely()
    }

    private external fun nativeMediaState(id: Long)
    private external fun nativeMediaFrame(id: Long, pixels: java.nio.ByteBuffer, width: Int, height: Int, rowStride: Int)
}
