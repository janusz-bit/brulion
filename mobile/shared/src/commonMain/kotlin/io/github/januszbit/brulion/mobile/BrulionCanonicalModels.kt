package io.github.januszbit.brulion.mobile

/**
 * All 20 canonical `SettingsSectionId` sections shared across desktop, web, and mobile shells
 * (`web/src/views/settings/types.ts` & `tests/android/mobile-surface-manifest.json`).
 */
enum class MobileSettingsSection(val id: String, val androidOnly: Boolean = false) {
    Appearance("appearance"),
    Editor("editor"),
    Layout("layout"),
    Shortcuts("shortcuts"),
    Language("language"),
    Vault("vault"),
    Sync("sync"),
    Ai("ai"),
    Media("media"),
    Security("security"),
    Reminders("reminders"),
    Backups("backups"),
    System("system"),
    About("about"),
    Integrations("integrations"),
    Automation("automation"),
    Io("io"),
    Publish("publish"),
    Extensions("extensions"),
    Android("android", androidOnly = true),
}

/**
 * All 6 canonical auxiliary views/dialogs shared across every native shell.
 */
enum class MobileAuxiliaryView(val id: String, val titleKey: String) {
    StartView("StartView", "aux.start"),
    IntroView("IntroView", "aux.intro"),
    DrawingBoard("DrawingBoard", "aux.drawing_board"),
    ScanView("ScanView", "aux.scan"),
    BackupsView("BackupsView", "aux.backups"),
    LogsView("LogsView", "aux.logs"),
}

/** Drawing tool kinds supported by Compose `Canvas` in [MobileAuxiliaryView.DrawingBoard]. */
enum class DrawingStrokeTool(val id: String, val strokeWidthPx: Float) {
    Pen("pen", 4f),
    Highlighter("highlighter", 16f),
    Eraser("eraser", 24f),
}

data class DrawingPoint(
    val x: Float,
    val y: Float,
)

data class DrawingStroke(
    val id: Int,
    val tool: DrawingStrokeTool,
    val colorArgb: Long,
    val points: List<DrawingPoint>,
)

/**
 * Reconciled reminder item returned by Blood `reminders_reconcile` / `reminders_next_due`.
 * When `app_locked == true`, Blood enforces `title == "Locked"`, `body == ""`, `redacted == true`.
 */
data class ReconciledReminderView(
    val id: String,
    val source: String,
    val title: String,
    val body: String,
    val dueEpochSec: Long,
    val snoozedUntilSec: Long,
    val dismissed: Boolean,
    val redacted: Boolean,
)

/**
 * Honest fail-closed status banner for host calls or RPCs that cannot run directly inside
 * Blood (`delegate_rust_ffi`, `host_tls_required`, `host_runtime_required`, or errors).
 */
enum class HostStatusKind {
    Ok,
    DelegateRustFfi,
    HostTlsRequired,
    HostRuntimeRequired,
    Error,
}

data class HostStatusBanner(
    val kind: HostStatusKind,
    val command: String,
    val message: String,
)

/**
 * Dynamic `FLAG_SECURE` policy matching Brulion's Android privacy contract:
 * never allow OS screenshots or recent-apps previews while locked, viewing an
 * encrypted `.mdenc` note, or when explicit screen-capture protection is enabled.
 */
object BrulionFlagSecurePolicy {
    fun shouldEnableFlagSecure(
        appLocked: Boolean,
        activePagePath: String?,
        explicitScreenProtection: Boolean,
        activeNoteEncrypted: Boolean = false,
    ): Boolean {
        if (appLocked || explicitScreenProtection || activeNoteEncrypted) return true
        val norm = activePagePath?.trim()?.lowercase() ?: return false
        return norm.endsWith(".mdenc")
    }
}

/** Classifies a `HostReply` or `RpcResponse` honestly without ever masking fail-closed errors. */
object HostReplyClassifier {
    fun classify(command: String, response: RpcResponse): HostStatusBanner = when {
        response.ok -> HostStatusBanner(
            kind = HostStatusKind.Ok,
            command = command,
            message = response.json.take(180),
        )
        response.json.contains("delegate_rust_ffi") -> HostStatusBanner(
            kind = HostStatusKind.DelegateRustFfi,
            command = command,
            message = "Routed fail-closed to audited Rust FFI (libbrulion_platform_ffi)",
        )
        response.json.contains("host_tls_required") || response.json.contains("\"route\":\"HostTlsRequired\"") -> HostStatusBanner(
            kind = HostStatusKind.HostTlsRequired,
            command = command,
            message = "HTTPS/TLS host transport required (rustls adapter not attached on this session)",
        )
        response.json.contains("host_runtime_required") ||
            response.json.contains("\"route\":\"HostRuntimeRequired\"") ||
            response.json.contains("host_image_codec_required") ||
            response.json.contains("host_pdf_codec_required") ||
            response.json.contains("host_pty_required") ||
            response.json.contains("host_stt_runtime_required") ||
            response.json.contains("host_sandbox_vm_required") ||
            response.json.contains("host_process_runtime_required") ||
            response.json.contains("host_llm_provider_required") -> HostStatusBanner(
            kind = HostStatusKind.HostRuntimeRequired,
            command = command,
            message = "External host runtime required (not attached on this session)",
        )
        else -> HostStatusBanner(
            kind = HostStatusKind.Error,
            command = command,
            message = response.error.ifBlank { response.json }.take(200),
        )
    }
}
