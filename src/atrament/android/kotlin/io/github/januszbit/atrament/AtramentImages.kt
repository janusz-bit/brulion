// The platform's image decoders for Atrament (docs/ATRAMENT.md "M5: Qt Quick out"): what
// AndroidPlatform::decodeImage asks for through JNI, from any thread — Android's ImageDecoder
// (PNG, JPEG, WebP, GIF's first frame, HEIF, AVIF where the device has it) into a software bitmap,
// its longer side at most maxSide; the native side copies its premultiplied RGBA pixels.
package io.github.januszbit.atrament

import android.graphics.Bitmap
import android.graphics.ImageDecoder
import java.nio.ByteBuffer
import kotlin.math.max
import kotlin.math.roundToInt

object AtramentImages {
    @JvmStatic
    fun decode(bytes: ByteArray, maxSide: Int): Bitmap? = try {
        val bitmap = ImageDecoder.decodeBitmap(ImageDecoder.createSource(ByteBuffer.wrap(bytes))) { decoder, info, _ ->
            decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
            val w = info.size.width
            val h = info.size.height
            val longer = max(w, h)
            if (maxSide in 1 until longer) {
                val scale = maxSide.toFloat() / longer
                decoder.setTargetSize(max(1, (w * scale).roundToInt()), max(1, (h * scale).roundToInt()))
            }
        }
        if (bitmap.config == Bitmap.Config.ARGB_8888) bitmap else bitmap.copy(Bitmap.Config.ARGB_8888, false)
    } catch (_: Exception) {
        null
    }
}
