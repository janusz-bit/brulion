package io.github.januszbit.brulion.mobile

import android.graphics.BitmapFactory
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap

actual fun decodePngImageBitmap(bytes: ByteArray): ImageBitmap? {
    if (BrulionPdfPngValidator.validatePngBytes(bytes) == null) return null
    return try {
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.asImageBitmap()
    } catch (_: Throwable) {
        null
    }
}
