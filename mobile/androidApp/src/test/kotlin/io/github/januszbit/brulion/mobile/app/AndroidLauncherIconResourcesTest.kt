package io.github.januszbit.brulion.mobile.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.w3c.dom.Element
import java.io.File
import java.nio.ByteBuffer
import java.nio.ByteOrder
import javax.xml.parsers.DocumentBuilderFactory

class AndroidLauncherIconResourcesTest {

    private val androidNs = "http://schemas.android.com/apk/res/android"
    private val pngMagic = byteArrayOf(
        0x89.toByte(), 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A,
    )

    private fun parseXml(file: File): Element {
        assertTrue("Expected XML file to exist: ${file.path}", file.isFile)
        val factory = DocumentBuilderFactory.newInstance().apply {
            isNamespaceAware = true
        }
        return factory.newDocumentBuilder().parse(file).documentElement
    }

    private fun readPngSize(file: File): Pair<Int, Int> {
        assertTrue("Expected PNG file to exist: ${file.path}", file.isFile)
        val bytes = file.readBytes()
        assertTrue("PNG file too small: ${file.path} (${bytes.size} B)", bytes.size >= 24)
        for (i in pngMagic.indices) {
            assertEquals("Invalid PNG magic byte $i in ${file.path}", pngMagic[i], bytes[i])
        }
        val ihdrType = String(bytes, 12, 4, Charsets.US_ASCII)
        assertEquals("Expected IHDR chunk in ${file.path}", "IHDR", ihdrType)
        val width = ByteBuffer.wrap(bytes, 16, 4).order(ByteOrder.BIG_ENDIAN).int
        val height = ByteBuffer.wrap(bytes, 20, 4).order(ByteOrder.BIG_ENDIAN).int
        return width to height
    }

    @Test
    fun manifestDeclaresLauncherIconsAndNoForbiddenPermissions() {
        val manifest = parseXml(File("src/main/AndroidManifest.xml"))
        val applications = manifest.getElementsByTagName("application")
        assertEquals("Expected exactly one <application> element", 1, applications.length)
        val app = applications.item(0) as Element

        assertEquals(
            "android:icon must reference @mipmap/ic_launcher",
            "@mipmap/ic_launcher",
            app.getAttributeNS(androidNs, "icon"),
        )
        assertEquals(
            "android:roundIcon must reference @mipmap/ic_launcher_round",
            "@mipmap/ic_launcher_round",
            app.getAttributeNS(androidNs, "roundIcon"),
        )

        val forbidden = setOf(
            "android.permission.RECORD_AUDIO",
            "android.permission.MODIFY_AUDIO_SETTINGS",
            "android.permission.CAMERA",
            "android.permission.ACCESS_NETWORK_STATE",
        )
        val perms = manifest.getElementsByTagName("uses-permission")
        for (i in 0 until perms.length) {
            val el = perms.item(i) as Element
            val name = el.getAttributeNS(androidNs, "name")
            assertFalse("Forbidden permission present in AndroidManifest.xml: $name", name in forbidden)
        }
    }

    @Test
    fun adaptiveIconsAndBackgroundColorAreValid() {
        for (name in listOf("ic_launcher.xml", "ic_launcher_round.xml")) {
            val root = parseXml(File("src/main/res/mipmap-anydpi-v26/$name"))
            assertEquals("Expected <adaptive-icon> root in $name", "adaptive-icon", root.tagName)
            val foregrounds = root.getElementsByTagName("foreground")
            val backgrounds = root.getElementsByTagName("background")
            assertEquals("Expected one <foreground> in $name", 1, foregrounds.length)
            assertEquals("Expected one <background> in $name", 1, backgrounds.length)
            assertEquals(
                "@mipmap/ic_launcher_foreground",
                (foregrounds.item(0) as Element).getAttributeNS(androidNs, "drawable"),
            )
            assertEquals(
                "@color/ic_launcher_background",
                (backgrounds.item(0) as Element).getAttributeNS(androidNs, "drawable"),
            )
        }

        val bgRoot = parseXml(File("src/main/res/values/ic_launcher_background.xml"))
        val colors = bgRoot.getElementsByTagName("color")
        var bgValue: String? = null
        for (i in 0 until colors.length) {
            val el = colors.item(i) as Element
            if (el.getAttribute("name") == "ic_launcher_background") {
                bgValue = el.textContent.trim()
            }
        }
        assertNotNull("Missing <color name=\"ic_launcher_background\">", bgValue)
        assertTrue(
            "Expected hex color #283045 for ic_launcher_background, got '$bgValue'",
            bgValue == "#283045",
        )
    }

    @Test
    fun mipmapPngIconsExistWithExpectedMagicAndDimensions() {
        val expected = mapOf(
            "mipmap-mdpi" to Triple(48, 48, 108),
            "mipmap-hdpi" to Triple(72, 72, 162),
            "mipmap-xhdpi" to Triple(96, 96, 216),
            "mipmap-xxhdpi" to Triple(144, 144, 324),
            "mipmap-xxxhdpi" to Triple(192, 192, 432),
        )
        for ((dir, dims) in expected) {
            val (launcherSize, roundSize, fgSize) = dims
            assertEquals(
                "Unexpected size for $dir/ic_launcher.png",
                launcherSize to launcherSize,
                readPngSize(File("src/main/res/$dir/ic_launcher.png")),
            )
            assertEquals(
                "Unexpected size for $dir/ic_launcher_round.png",
                roundSize to roundSize,
                readPngSize(File("src/main/res/$dir/ic_launcher_round.png")),
            )
            assertEquals(
                "Unexpected size for $dir/ic_launcher_foreground.png",
                fgSize to fgSize,
                readPngSize(File("src/main/res/$dir/ic_launcher_foreground.png")),
            )
        }
    }

    @Test
    fun mainActivityWiresRealDocumentImportAndOneTimeSeeding() {
        val source = File("src/main/kotlin/io/github/januszbit/brulion/mobile/app/MainActivity.kt").readText()
        assertFalse(
            "MainActivity must not report fake \"Validated ...\" success without importing bytes",
            source.contains("\"Validated "),
        )
        assertTrue(
            "MainActivity must open document stream via openInputStream",
            source.contains("openInputStream"),
        )
        assertTrue(
            "MainActivity must delegate document writes to VaultDocumentImporter.importStream",
            source.contains("VaultDocumentImporter.importStream"),
        )
        assertTrue(
            "MainActivity must delegate sample seeding to SampleNotebookSeeder.seedOnceIfFreshInstall",
            source.contains("SampleNotebookSeeder.seedOnceIfFreshInstall"),
        )
        assertFalse(
            "MainActivity must not unconditionally re-seed whenever eng.listPages().isEmpty()",
            Regex("""if\s*\(\s*eng\.listPages\(\)\.isEmpty\(\)\s*\)\s*\{\s*eng\.seedSampleNotebook\(\)""").containsMatchIn(source),
        )
    }
}
