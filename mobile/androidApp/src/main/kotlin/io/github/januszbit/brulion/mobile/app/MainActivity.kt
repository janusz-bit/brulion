package io.github.januszbit.brulion.mobile.app

import android.content.Context
import android.content.SharedPreferences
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
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.compose.runtime.LaunchedEffect
import io.github.januszbit.brulion.mobile.BrulionHybridJni
import io.github.januszbit.brulion.mobile.BrulionMobileApp
import io.github.januszbit.brulion.mobile.BrulionMobileController
import io.github.januszbit.brulion.mobile.JniBrulionEngine
import io.github.januszbit.brulion.mobile.MobileDestination
import io.github.januszbit.brulion.mobile.MobileLocale
import io.github.januszbit.brulion.mobile.MobileSessionSnapshot
import io.github.januszbit.brulion.mobile.MobileSettingsSection
import io.github.januszbit.brulion.mobile.Nocny2Palette
import io.github.januszbit.brulion.mobile.Papier2Palette
import java.io.File
import java.time.Instant
import java.util.concurrent.Executors
import java.util.concurrent.RejectedExecutionException

/**
 * Native Android Activity hosting the Compose Multiplatform Mobile UI over
 * `libbrulion_blood` (229 pure-Blood RPCs, 272 host commands, UI orchestration & i18n) +
 * audited Rust `libbrulion_platform_ffi` (ChaCha20-Poly1305/Argon2id E2EE, HostEffect executors & TLS),
 * integrated with [AndroidPlatformServices], [BrulionAlarmReceiver], [BrulionGlanceWidgetProvider],
 * and permission-free [ActivityResultContracts.OpenDocument] scanning via [BrulionDocumentScannerBridge].
 */
class MainActivity : ComponentActivity() {
    internal class SessionViewModel(
        val engine: JniBrulionEngine,
        val controller: BrulionMobileController,
    ) : ViewModel() {
        override fun onCleared() {
            engine.close()
        }
    }

    private var activeController: BrulionMobileController? = null
    private lateinit var platformServices: AndroidPlatformServices
    private val importExecutor = Executors.newSingleThreadExecutor { runnable ->
        Thread(runnable, "brulion-doc-import").apply { isDaemon = true }
    }

    private fun vaultDirectory(): File = File(filesDir, "vault").apply { mkdirs() }

    private val openDocumentLauncher = registerForActivityResult(
        ActivityResultContracts.OpenDocument(),
    ) { uri ->
        handlePickedDocument(uri)
    }

    /** Launches Android's system document picker without requesting `CAMERA` permission. */
    fun launchDocumentPicker() {
        openDocumentLauncher.launch(BrulionDocumentScannerBridge.ALLOWED_MIME_TYPES.toTypedArray())
    }

    private fun postScanStatus(statusMessage: String, imported: Boolean) {
        runOnUiThread {
            if (isFinishing || isDestroyed) return@runOnUiThread
            val ctrl = activeController ?: return@runOnUiThread
            if (imported) {
                ctrl.refreshAll()
                ctrl.refreshDestinationData(MobileDestination.Attachments)
            }
            ctrl.reportScanStatus(statusMessage)
        }
    }

    private fun handlePickedDocument(uri: Uri?) {
        if (uri == null || activeController == null) return
        val resolver = contentResolver
        val targetVaultDir = vaultDirectory()
        try {
            importExecutor.execute {
                var displayName = uri.lastPathSegment
                    ?.substringAfterLast('/')
                    ?.substringAfterLast(':')
                    .orEmpty()
                var sizeBytes = BrulionDocumentScannerBridge.UNKNOWN_SIZE_BYTES
                var hasKnownSize = false
                try {
                    resolver.query(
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
                                hasKnownSize = true
                            }
                        }
                    }
                } catch (_: Exception) {
                    // Keep URI-derived fallback metadata; stream copy enforces actual bounds.
                }

                val mimeType = try {
                    resolver.getType(uri).orEmpty()
                } catch (_: Exception) {
                    ""
                }

                val validation = BrulionDocumentScannerBridge.validateUriCandidate(
                    uri = uri,
                    displayName = displayName,
                    mimeType = mimeType,
                    sizeBytes = if (hasKnownSize) sizeBytes else BrulionDocumentScannerBridge.UNKNOWN_SIZE_BYTES,
                    allowUnknownSize = !hasKnownSize,
                )
                val accepted = when (validation) {
                    is DocumentImportResult.Accepted -> validation
                    is DocumentImportResult.Rejected -> {
                        postScanStatus("Rejected (${validation.code}): ${validation.message}", imported = false)
                        return@execute
                    }
                }

                val stream = try {
                    resolver.openInputStream(uri)
                } catch (_: SecurityException) {
                    postScanStatus("Rejected (permission_denied): Could not read selected document.", imported = false)
                    return@execute
                } catch (ex: Exception) {
                    postScanStatus(
                        "Rejected (unreadable_stream): ${ex.message ?: "Could not open document stream."}",
                        imported = false,
                    )
                    return@execute
                }
                if (stream == null) {
                    postScanStatus("Rejected (unreadable_stream): Could not open document stream.", imported = false)
                    return@execute
                }

                when (
                    val outcome = VaultDocumentImporter.importStream(
                        vaultDir = targetVaultDir,
                        relativePath = accepted.vaultRelativePath,
                        inputStream = stream,
                        maxBytes = BrulionDocumentScannerBridge.MAX_IMPORT_BYTES,
                        collisionPolicy = ImportCollisionPolicy.RENAME_WITH_SUFFIX,
                    )
                ) {
                    is VaultImportOutcome.Imported -> {
                        postScanStatus(
                            "Imported ${outcome.vaultRelativePath} (${accepted.normalizedMimeType}, ${outcome.bytesWritten} B)",
                            imported = true,
                        )
                    }
                    is VaultImportOutcome.Rejected -> {
                        postScanStatus("Rejected (${outcome.code}): ${outcome.message}", imported = false)
                    }
                }
            }
        } catch (_: RejectedExecutionException) {
            // Activity is shutting down.
        }
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        val snapshot = activeController?.exportSessionSnapshot() ?: return
        outState.putBoolean(STATE_DARK_THEME, snapshot.darkTheme)
        outState.putString(STATE_LOCALE, snapshot.locale.code)
        outState.putString(STATE_DESTINATION, snapshot.destination.id)
        outState.putString(STATE_SETTINGS_SECTION, snapshot.activeSettingsSection.id)
        outState.putBoolean(STATE_EXPLICIT_SCREEN_PROTECT, snapshot.explicitScreenProtection)
        if (snapshot.activePagePath != null) {
            outState.putString(STATE_ACTIVE_PAGE_PATH, snapshot.activePagePath)
        }
        if (snapshot.dirtyPagePath != null) {
            outState.putString(STATE_DIRTY_PAGE_PATH, snapshot.dirtyPagePath)
            outState.putString(STATE_DIRTY_TITLE, snapshot.dirtyTitle)
            outState.putStringArrayList(STATE_DIRTY_LINES, ArrayList(snapshot.dirtyLines))
            outState.putInt(STATE_DIRTY_ACTIVE_LINE, snapshot.dirtyActiveLineIdx)
        }
    }

    private fun readSavedSnapshot(savedInstanceState: Bundle?): MobileSessionSnapshot? {
        if (savedInstanceState == null) return null
        val localeCode = savedInstanceState.getString(STATE_LOCALE)
        val locale = MobileLocale.entries.firstOrNull { it.code == localeCode } ?: MobileLocale.En
        val destId = savedInstanceState.getString(STATE_DESTINATION)
        val dest = MobileDestination.entries.firstOrNull { it.id == destId } ?: MobileDestination.Journal
        val secId = savedInstanceState.getString(STATE_SETTINGS_SECTION)
        val sec = MobileSettingsSection.entries.firstOrNull { it.id == secId } ?: MobileSettingsSection.Appearance
        return MobileSessionSnapshot(
            darkTheme = savedInstanceState.getBoolean(STATE_DARK_THEME, true),
            locale = locale,
            destination = dest,
            activeSettingsSection = sec,
            explicitScreenProtection = savedInstanceState.getBoolean(STATE_EXPLICIT_SCREEN_PROTECT, false),
            activePagePath = savedInstanceState.getString(STATE_ACTIVE_PAGE_PATH),
            dirtyPagePath = savedInstanceState.getString(STATE_DIRTY_PAGE_PATH),
            dirtyTitle = savedInstanceState.getString(STATE_DIRTY_TITLE).orEmpty(),
            dirtyLines = savedInstanceState.getStringArrayList(STATE_DIRTY_LINES).orEmpty(),
            dirtyActiveLineIdx = savedInstanceState.getInt(STATE_DIRTY_ACTIVE_LINE, 0),
        )
    }

    override fun onResume() {
        super.onResume()
        val ctrl = activeController
        if (ctrl != null) {
            ctrl.refreshLockStatus()
            platformServices.applyActivityPrivacy(this, locked = ctrl.state.shouldEnableFlagSecure)
            BrulionAlarmReceiver.persistLockState(applicationContext, ctrl.state.appLocked)
        }
    }

    override fun onPause() {
        activeController?.clearSecretInputs()
        super.onPause()
    }

    override fun onDestroy() {
        importExecutor.shutdown()
        activeController = null
        super.onDestroy()
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()

        val services = AndroidPlatformServices(applicationContext)
        platformServices = services
        BrulionAlarmReceiver.ensureNotificationChannel(applicationContext)
        val configDir = File(filesDir, "brulion-config").apply { mkdirs() }
        val dataDir = File(filesDir, "brulion-data").apply { mkdirs() }
        val vaultDir = vaultDirectory()
        val seedStore = SharedPreferencesSampleSeedFlagStore(
            applicationContext.getSharedPreferences(SampleNotebookSeeder.PREFS_NAME, Context.MODE_PRIVATE),
        )
        val savedSnapshot = readSavedSnapshot(savedInstanceState)
        val session = ViewModelProvider(
            this,
            object : ViewModelProvider.Factory {
                @Suppress("UNCHECKED_CAST")
                override fun <T : ViewModel> create(modelClass: Class<T>): T {
                    val engine = JniBrulionEngine.openDisk(
                        configDir = configDir.absolutePath,
                        dataDir = dataDir.absolutePath,
                        vaultDir = vaultDir.absolutePath,
                        platform = BrulionHybridJni.PLATFORM_ANDROID,
                    ).also { eng ->
                        SampleNotebookSeeder.seedOnceIfFreshInstall(
                            store = seedStore,
                            hasExistingNotes = {
                                eng.listPages().isNotEmpty() ||
                                    SampleNotebookSeeder.vaultDirectoryHasNotes(vaultDir)
                            },
                            seedSampleNotebook = { eng.seedSampleNotebook() },
                        )
                    }
                    val controller = BrulionMobileController(engine)
                    savedSnapshot?.let { controller.restoreSessionSnapshot(it) }
                    return SessionViewModel(engine, controller) as T
                }
            },
        )[SessionViewModel::class.java]
        activeController = session.controller
        // Synchronously apply FLAG_SECURE before the first frame paints when locked/encrypted.
        services.applyActivityPrivacy(this, locked = session.controller.state.shouldEnableFlagSecure)

        setContent {
            val controller = remember(session) { session.controller }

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
                services.applyActivityPrivacy(this@MainActivity, locked = flagSecure)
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

    companion object {
        private const val STATE_DARK_THEME = "brulion_dark_theme"
        private const val STATE_LOCALE = "brulion_locale"
        private const val STATE_DESTINATION = "brulion_destination"
        private const val STATE_SETTINGS_SECTION = "brulion_settings_section"
        private const val STATE_EXPLICIT_SCREEN_PROTECT = "brulion_explicit_screen_protect"
        private const val STATE_ACTIVE_PAGE_PATH = "brulion_active_page_path"
        private const val STATE_DIRTY_PAGE_PATH = "brulion_dirty_page_path"
        private const val STATE_DIRTY_TITLE = "brulion_dirty_title"
        private const val STATE_DIRTY_LINES = "brulion_dirty_lines"
        private const val STATE_DIRTY_ACTIVE_LINE = "brulion_dirty_active_line"
    }
}

private class SharedPreferencesSampleSeedFlagStore(
    private val prefs: SharedPreferences,
) : SampleSeedFlagStore {
    override fun isSampleNotebookSeeded(): Boolean =
        prefs.getBoolean(SampleNotebookSeeder.KEY_SAMPLE_NOTEBOOK_SEEDED, false)

    override fun markSampleNotebookSeeded() {
        prefs.edit().putBoolean(SampleNotebookSeeder.KEY_SAMPLE_NOTEBOOK_SEEDED, true).apply()
    }
}
