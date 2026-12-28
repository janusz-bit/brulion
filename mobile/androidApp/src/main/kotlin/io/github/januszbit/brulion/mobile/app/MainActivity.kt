package io.github.januszbit.brulion.mobile.app

import android.net.Uri
import android.os.Bundle
import android.provider.OpenableColumns
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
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
import java.time.Instant

/**
 * Native Android Activity hosting the Compose Multiplatform Mobile UI over
 * `libbrulion_blood` (229 pure-Blood RPCs, 272 host commands, UI orchestration & i18n) +
 * audited Rust `libbrulion_platform_ffi` (ChaCha20-Poly1305/Argon2id E2EE, HostEffect executors & TLS),
 * integrated with [AndroidPlatformServices], [BrulionAlarmReceiver], [BrulionGlanceWidgetProvider],
 * and permission-free [ActivityResultContracts.OpenDocument] scanning via [BrulionDocumentScannerBridge].
 */
class MainActivity : ComponentActivity() {
    private var activeController: BrulionMobileController? = null

    private val openDocumentLauncher = registerForActivityResult(
        ActivityResultContracts.OpenDocument(),
    ) { uri ->
        handlePickedDocument(uri)
    }

    /** Launches Android's system document picker without requesting `CAMERA` permission. */
    fun launchDocumentPicker() {
        openDocumentLauncher.launch(BrulionDocumentScannerBridge.ALLOWED_MIME_TYPES.toTypedArray())
    }

    private fun handlePickedDocument(uri: Uri?) {
        val ctrl = activeController ?: return
        if (uri == null) return

        var displayName = uri.lastPathSegment?.substringAfterLast('/').orEmpty()
        var sizeBytes = -1L
        contentResolver.query(
            uri,
            arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE),
            null,
            null,
            null,
        )?.use { cursor ->
            if (cursor.moveToFirst()) {
                val nameIdx = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                if (nameIdx >= 0 && !cursor.isNull(nameIdx)) {
                    displayName = cursor.getString(nameIdx)
                }
                val sizeIdx = cursor.getColumnIndex(OpenableColumns.SIZE)
                if (sizeIdx >= 0 && !cursor.isNull(sizeIdx)) {
                    sizeBytes = cursor.getLong(sizeIdx)
                }
            }
        }
        val mimeType = contentResolver.getType(uri).orEmpty()

        when (
            val result = BrulionDocumentScannerBridge.validateUriCandidate(
                uri = uri,
                displayName = displayName,
                mimeType = mimeType,
                sizeBytes = sizeBytes,
            )
        ) {
            is DocumentImportResult.Accepted -> {
                ctrl.reportScanStatus("Validated ${result.vaultRelativePath} (${result.normalizedMimeType}, ${result.sizeBytes} B)")
            }
            is DocumentImportResult.Rejected -> {
                ctrl.reportScanStatus("Rejected (${result.code}): ${result.message}")
            }
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()

        val services = AndroidPlatformServices(applicationContext)
        BrulionAlarmReceiver.ensureNotificationChannel(applicationContext)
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

            DisposableEffect(engine, controller) {
                activeController = controller
                onDispose {
                    if (activeController === controller) {
                        activeController = null
                    }
                    engine.close()
                }
            }

            BackHandler(enabled = controller.canNavigateBack()) {
                controller.navigateBack()
            }

            val dark = controller.state.darkTheme
            val flagSecure = controller.state.shouldEnableFlagSecure
            val appLocked = controller.state.appLocked
            val localeCode = controller.state.locale.code
            val pages = controller.state.pages
            val tasks = controller.state.tasks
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
            LaunchedEffect(appLocked, pages, tasks) {
                BrulionAlarmReceiver.persistLockState(applicationContext, appLocked)
                BrulionGlanceWidgetProvider.updateAllWidgets(
                    context = applicationContext,
                    notes = pages.map { page ->
                        WidgetNoteItem(
                            path = page.path,
                            title = page.title,
                            favorite = page.favorite,
                        )
                    },
                    tasks = tasks.map { task ->
                        WidgetTaskItem(
                            id = "${task.path}:${task.lineIdx}",
                            path = task.path,
                            pageTitle = task.pageTitle,
                            text = task.text,
                            due = task.due,
                            overdue = task.overdue,
                            done = task.done,
                        )
                    },
                    generatedAtIso = Instant.now().toString(),
                    appLocked = appLocked,
                )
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
                BrulionMobileApp(
                    controller = controller,
                    onPickDocument = ::launchDocumentPicker,
                )
            }
        }
    }
}
