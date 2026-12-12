// Brulion — offline-first Markdown notes. SPDX-License-Identifier: AGPL-3.0-or-later

package io.github.januszbit.brulion.android

import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaFormat
import android.media.MediaMuxer
import java.io.File
import java.io.IOException
import java.io.RandomAccessFile
import java.nio.ByteBuffer
import java.nio.ByteOrder

/**
 * Encodes 16-bit PCM WAV voice recordings into AAC-LC MPEG-4 (`.m4a`) via `MediaCodec` + `MediaMuxer`.
 */
internal object AudioEncoder {
  private const val TIMEOUT_US = 10_000L
  private const val BIT_RATE_PER_CHANNEL = 64_000

  internal data class Wav(val rate: Int, val channels: Int, val dataStart: Long, val dataSize: Long)

  fun wavToM4a(wav: String, m4a: String): String =
    try {
      encode(File(wav), File(m4a))
      ""
    } catch (e: Exception) {
      File(m4a).delete()
      e.message ?: e.toString()
    }

  internal fun readWav(input: RandomAccessFile): Wav {
    val header = ByteArray(12)
    input.readFully(header)
    if (String(header, 0, 4, Charsets.US_ASCII) != "RIFF" || String(header, 8, 4, Charsets.US_ASCII) != "WAVE") {
      throw IOException("not a WAV file")
    }
    var rate = 0
    var channels = 0
    var bits = 0
    val chunk = ByteArray(8)
    while (input.filePointer + 8 <= input.length()) {
      input.readFully(chunk)
      val id = String(chunk, 0, 4, Charsets.US_ASCII)
      val size = ByteBuffer.wrap(chunk, 4, 4).order(ByteOrder.LITTLE_ENDIAN).int.toLong() and 0xffffffffL
      if (id == "fmt ") {
        if (size < 16L) throw IOException("truncated fmt chunk")
        val fmt = ByteArray(16)
        input.readFully(fmt)
        val b = ByteBuffer.wrap(fmt).order(ByteOrder.LITTLE_ENDIAN)
        if (b.getShort(0).toInt() != 1) throw IOException("not PCM")
        channels = b.getShort(2).toInt()
        rate = b.getInt(4)
        bits = b.getShort(14).toInt()
        val next = input.filePointer + (size - 16L) + (size and 1L)
        if (next < input.filePointer || next > input.length()) throw IOException("truncated fmt chunk")
        input.seek(next)
      } else if (id == "data") {
        if (bits != 16 || rate <= 0 || channels !in 1..2) throw IOException("not 16-bit mono or stereo")
        val start = input.filePointer
        return Wav(rate, channels, start, minOf(size, input.length() - start))
      } else {
        val next = input.filePointer + size + (size and 1L)
        if (next < input.filePointer || next > input.length()) break
        input.seek(next)
      }
    }
    throw IOException("no samples")
  }

  private fun encode(wavFile: File, m4aFile: File) {
    RandomAccessFile(wavFile, "r").use { input ->
      val wav = readWav(input)
      input.seek(wav.dataStart)
      val format = MediaFormat.createAudioFormat(MediaFormat.MIMETYPE_AUDIO_AAC, wav.rate, wav.channels)
      format.setInteger(MediaFormat.KEY_AAC_PROFILE, MediaCodecInfo.CodecProfileLevel.AACObjectLC)
      format.setInteger(MediaFormat.KEY_BIT_RATE, BIT_RATE_PER_CHANNEL * wav.channels)
      format.setInteger(MediaFormat.KEY_MAX_INPUT_SIZE, 16384)
      val codec = MediaCodec.createEncoderByType(MediaFormat.MIMETYPE_AUDIO_AAC)
      val muxer = MediaMuxer(m4aFile.path, MediaMuxer.OutputFormat.MUXER_OUTPUT_MPEG_4)
      try {
        codec.configure(format, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
        codec.start()
        pump(codec, muxer, input, wav)
      } finally {
        try { codec.stop() } catch (_: IllegalStateException) {}
        codec.release()
        try { muxer.release() } catch (_: IllegalStateException) {}
      }
    }
  }

  private fun pump(codec: MediaCodec, muxer: MediaMuxer, input: RandomAccessFile, wav: Wav) {
    val frameBytes = 2 * wav.channels
    var left = wav.dataSize - wav.dataSize % frameBytes
    var frames = 0L
    var inputDone = false
    var track = -1
    val info = MediaCodec.BufferInfo()
    while (true) {
      if (!inputDone) {
        val index = codec.dequeueInputBuffer(TIMEOUT_US)
        if (index >= 0) {
          val buffer = codec.getInputBuffer(index)!!
          val bytes = minOf(left, (buffer.capacity() - buffer.capacity() % frameBytes).toLong()).toInt()
          val chunk = ByteArray(bytes)
          input.readFully(chunk)
          buffer.clear()
          buffer.put(chunk)
          val timeUs = frames * 1_000_000L / wav.rate
          left -= bytes
          frames += bytes / frameBytes
          inputDone = left <= 0
          codec.queueInputBuffer(index, 0, bytes, timeUs, if (inputDone) MediaCodec.BUFFER_FLAG_END_OF_STREAM else 0)
        }
      }
      val out = codec.dequeueOutputBuffer(info, TIMEOUT_US)
      when {
        out == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED -> {
          track = muxer.addTrack(codec.outputFormat)
          muxer.start()
        }
        out >= 0 -> {
          val buffer = codec.getOutputBuffer(out)!!
          val config = info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG != 0
          if (info.size > 0 && !config && track >= 0) {
            buffer.position(info.offset)
            buffer.limit(info.offset + info.size)
            muxer.writeSampleData(track, buffer, info)
          }
          codec.releaseOutputBuffer(out, false)
          if (info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM != 0) {
            if (track < 0) throw IOException("the encoder gave nothing")
            muxer.stop()
            return
          }
        }
      }
    }
  }
}
