package io.github.januszbit.brulion.mobile.app

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import io.github.januszbit.brulion.mobile.BrulionHybridJni
import io.github.januszbit.brulion.mobile.BrulionMobileApp
import io.github.januszbit.brulion.mobile.BrulionMobileController
import io.github.januszbit.brulion.mobile.JniBrulionEngine
import io.github.januszbit.brulion.mobile.Nocny2Palette
import io.github.januszbit.brulion.mobile.Papier2Palette
import java.io.File

/**
 * Native Android Activity hosting the Compose Multiplatform Mobile UI over
 * `libbrulion_blood` (229 pure-Blood RPCs, 272 host commands, UI orchestration & i18n) +
 * audited Rust `libbrulion_platform_ffi` (ChaCha20-Poly1305/Argon2id E2EE & TLS),
 * integrated with [AndroidPlatformServices].
 */
class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()

        val services = AndroidPlatformServices(applicationContext)
        val configDir = File(filesDir, "brulion-config").apply { mkdirs() }
        val dataDir = File(filesDir, "brulion-data").apply { mkdirs() }
        val vaultDir = File(filesDir, "vault").apply { mkdirs() }

        setContent {
            val engine = remember {
                JniBrulionEngine.openDisk(
                    configDir = configDir.absolutePath,
                    dataDir = dataDir.absolutePath,
                    vaultDir = vaultDir.absolutePath,
                    platform = BrulionHybridJni.PLATFORM_ANDROID,
                ).also { eng ->
                    if (eng.listPages().isEmpty()) {
                        eng.seedSampleNotebook()
                    }
                }
            }
            val controller = remember(engine) { BrulionMobileController(engine) }

            DisposableEffect(engine) {
                onDispose { engine.close() }
            }

            BackHandler(enabled = controller.canNavigateBack()) {
                controller.navigateBack()
            }

            val dark = controller.state.darkTheme
            val flagSecure = controller.state.shouldEnableFlagSecure
            val localeCode = controller.state.locale.code
            LaunchedEffect(dark, flagSecure) {
                enableEdgeToEdge(
                    statusBarStyle = if (dark) {
                        SystemBarStyle.dark(android.graphics.Color.TRANSPARENT)
                    } else {
                        SystemBarStyle.light(android.graphics.Color.TRANSPARENT, android.graphics.Color.TRANSPARENT)
                    },
                    navigationBarStyle = if (dark) {
                        SystemBarStyle.dark(android.graphics.Color.TRANSPARENT)
                    } else {
                        SystemBarStyle.light(android.graphics.Color.TRANSPARENT, android.graphics.Color.TRANSPARENT)
                    },
                )
                services.applyWindowSecurity(window, locked = flagSecure)
            }
            LaunchedEffect(localeCode) {
                services.rememberLanguage(localeCode)
            }

            val outerGround = if (dark) Nocny2Palette.ground else Papier2Palette.ground
            Box(
                modifier = Modifier
                    .fillMaxSize()
                    .background(outerGround)
                    .safeDrawingPadding(),
            ) {
                BrulionMobileApp(controller = controller)
            }
        }
    }
}
