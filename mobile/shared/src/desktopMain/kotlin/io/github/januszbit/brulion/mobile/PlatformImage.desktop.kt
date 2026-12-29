package io.github.januszbit.brulion.mobile

import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.toComposeImageBitmap
import org.jetbrains.skia.Image

actual fun decodePngImageBitmap(bytes: ByteArray): ImageBitmap? {
    if (BrulionPdfPngValidator.validatePngBytes(bytes) == null) return null
    return try {
        Image.makeFromEncoded(bytes).toComposeImageBitmap()
    } catch (_: Throwable) {
        null
    }
}
