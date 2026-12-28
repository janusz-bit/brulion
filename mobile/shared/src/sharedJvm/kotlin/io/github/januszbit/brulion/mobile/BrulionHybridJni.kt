package io.github.januszbit.brulion.mobile

import java.io.File
import java.nio.charset.StandardCharsets

/**
 * Native JNI bridge to `libbrulion_mobile_jni.so`, linking BOTH:
 * - `libbrulion_blood.so`: pure-Blood 229-RPC core, 272 host commands, UI orchestration & i18n (`brulion_cabi`)
 * - `libbrulion_platform_ffi.so`: audited Rust E2EE (`encryption.*`), App Lock (`lock.*`), and TLS
 */
object BrulionHybridJni {
    const val STATUS_OK = 0
    const val STATUS_INVALID_ARGUMENT = 1
    const val STATUS_INVALID_UTF8 = 2
    const val STATUS_RPC_ERROR = 3
    const val STATUS_INTERNAL_ERROR = 4
    const val STATUS_PANIC = 5
    const val STATUS_BUFFER_TOO_SMALL = 6

    const val PLATFORM_LINUX = 0
    const val PLATFORM_MACOS = 1
    const val PLATFORM_WINDOWS = 2
    const val PLATFORM_ANDROID = 3
    const val PLATFORM_IOS = 4
    const val PLATFORM_WEB = 5

    @Volatile
    private var loaded = false

    fun ensureLoaded() {
        if (loaded) return
        synchronized(this) {
            if (loaded) return
            val explicitDir = System.getProperty("brulion.jni.dir")
                ?: System.getenv("BRULION_JNI_DIR")
            if (!explicitDir.isNullOrBlank()) {
                val dir = File(explicitDir)
                val bloodLib = File(dir, "libbrulion_blood.so")
                val rustLib = File(dir, "libbrulion_platform_ffi.so")
                val jniLib = File(dir, "libbrulion_mobile_jni.so")
                if (bloodLib.isFile) System.load(bloodLib.absolutePath)
                if (rustLib.isFile) System.load(rustLib.absolutePath)
                System.load(jniLib.absolutePath)
            } else {
                System.loadLibrary("brulion_mobile_jni")
            }
            loaded = true
        }
    }

    data class NativeRpcResult(
        val status: Int,
        val json: String,
    ) {
        val isOk: Boolean get() = status == STATUS_OK
        val isRpcError: Boolean get() = status == STATUS_RPC_ERROR
        val isDelegatedToRustFfi: Boolean
            get() = status == STATUS_RPC_ERROR && json.contains("delegate_rust_ffi")
        val isHostTlsRequired: Boolean
            get() = status == STATUS_RPC_ERROR && (
                json.contains("host_tls_required") || json.contains("\"route\":\"HostTlsRequired\"")
            )
        val isHostRuntimeRequired: Boolean
            get() = status == STATUS_RPC_ERROR && (
                json.contains("host_runtime_required") ||
                    json.contains("\"route\":\"HostRuntimeRequired\"") ||
                    json.contains("host_image_codec_required") ||
                    json.contains("host_pdf_codec_required") ||
                    json.contains("host_pty_required")
            )
    }

    // Pure-Blood engine (`libbrulion_blood.so`)
    @JvmStatic external fun nativeBloodAbiVersion(): Int
    @JvmStatic external fun nativeBloodVersion(): ByteArray?
    @JvmStatic external fun nativeDesignTokensJson(): ByteArray?
    @JvmStatic external fun nativeBloodOpenMemory(platform: Int, outStatus: IntArray): Long
    @JvmStatic external fun nativeBloodOpenDisk(
        configDirUtf8: ByteArray,
        dataDirUtf8: ByteArray,
        platform: Int,
        outStatus: IntArray,
    ): Long
    @JvmStatic external fun nativeBloodClose(handle: Long): Int
    @JvmStatic external fun nativeBloodRpcCall(
        handle: Long,
        methodUtf8: ByteArray,
        paramsUtf8: ByteArray,
        outStatus: IntArray,
    ): ByteArray?
    @JvmStatic external fun nativeBloodPollEvents(handle: Long, outStatus: IntArray): ByteArray?
    @JvmStatic external fun nativeBloodPersistenceRev(handle: Long, outStatus: IntArray): Long
    @JvmStatic external fun nativeBloodHostCall(
        handle: Long,
        commandUtf8: ByteArray,
        paramsUtf8: ByteArray,
        outStatus: IntArray,
    ): ByteArray?
    @JvmStatic external fun nativeBloodUiAction(
        handle: Long,
        actionJsonUtf8: ByteArray,
        outStatus: IntArray,
    ): ByteArray?
    @JvmStatic external fun nativeBloodUiState(handle: Long, outStatus: IntArray): ByteArray?
    @JvmStatic external fun nativeBloodI18nTranslate(
        localeUtf8: ByteArray,
        keyUtf8: ByteArray,
        count: Long,
        hasCount: Int,
        outStatus: IntArray,
    ): ByteArray?

    // Audited Rust E2EE / App Lock / TLS engine (`libbrulion_platform_ffi.so`)
    @JvmStatic external fun nativeRustAbiVersion(): Int
    @JvmStatic external fun nativeRustVersion(): ByteArray?
    @JvmStatic external fun nativeRustOpenMemory(platform: Int, outStatus: IntArray): Long
    @JvmStatic external fun nativeRustOpenDisk(
        configDirUtf8: ByteArray,
        dataDirUtf8: ByteArray,
        platform: Int,
        outStatus: IntArray,
    ): Long
    @JvmStatic external fun nativeRustClose(handle: Long)
    @JvmStatic external fun nativeRustRpcCall(
        handle: Long,
        methodUtf8: ByteArray,
        paramsUtf8: ByteArray,
        outStatus: IntArray,
    ): ByteArray?
    @JvmStatic external fun nativeRustHostEffect(
        handle: Long,
        effectKindUtf8: ByteArray,
        payloadUtf8: ByteArray,
        outStatus: IntArray,
    ): ByteArray?

    fun bloodAbiVersion(): Int {
        ensureLoaded()
        return nativeBloodAbiVersion()
    }

    fun bloodVersion(): String {
        ensureLoaded()
        val bytes = nativeBloodVersion() ?: error("brulion_blood_version returned null")
        return String(bytes, StandardCharsets.UTF_8)
    }

    fun rustAbiVersion(): Int {
        ensureLoaded()
        return nativeRustAbiVersion()
    }

    fun rustVersion(): String {
        ensureLoaded()
        val bytes = nativeRustVersion() ?: error("brulion_ffi_version returned null")
        return String(bytes, StandardCharsets.UTF_8)
    }

    fun designTokensJson(): String {
        ensureLoaded()
        val bytes = nativeDesignTokensJson() ?: error("brulion_blood_design_tokens_json returned null")
        return String(bytes, StandardCharsets.UTF_8)
    }

    fun bloodOpenMemory(platform: Int = PLATFORM_ANDROID): Long {
        ensureLoaded()
        val st = IntArray(1)
        val h = nativeBloodOpenMemory(platform, st)
        check(st[0] == STATUS_OK && h != 0L) { "bloodOpenMemory failed: status=${st[0]}" }
        return h
    }

    fun bloodOpenDisk(configDir: String, dataDir: String, platform: Int = PLATFORM_ANDROID): Long {
        ensureLoaded()
        val st = IntArray(1)
        val h = nativeBloodOpenDisk(
            configDir.toByteArray(StandardCharsets.UTF_8),
            dataDir.toByteArray(StandardCharsets.UTF_8),
            platform,
            st,
        )
        check(st[0] == STATUS_OK && h != 0L) { "bloodOpenDisk failed: status=${st[0]}" }
        return h
    }

    fun bloodRpc(handle: Long, method: String, paramsJson: String = "{}"): NativeRpcResult {
        ensureLoaded()
        val st = IntArray(1)
        val out = nativeBloodRpcCall(
            handle,
            method.toByteArray(StandardCharsets.UTF_8),
            (paramsJson.ifEmpty { "{}" }).toByteArray(StandardCharsets.UTF_8),
            st,
        )
        val body = out?.let { String(it, StandardCharsets.UTF_8) } ?: ""
        return NativeRpcResult(st[0], body)
    }

    fun bloodPollEvents(handle: Long): String {
        ensureLoaded()
        val st = IntArray(1)
        val out = nativeBloodPollEvents(handle, st)
        check(st[0] == STATUS_OK && out != null) { "bloodPollEvents failed: status=${st[0]}" }
        return String(out, StandardCharsets.UTF_8)
    }

    fun bloodPersistenceRev(handle: Long): Long {
        ensureLoaded()
        val st = IntArray(1)
        val rev = nativeBloodPersistenceRev(handle, st)
        check(st[0] == STATUS_OK) { "bloodPersistenceRev failed: status=${st[0]}" }
        return rev
    }

    fun bloodClose(handle: Long): Int {
        ensureLoaded()
        return nativeBloodClose(handle)
    }

    fun bloodHostCall(handle: Long, command: String, paramsJson: String = "{}"): NativeRpcResult {
        ensureLoaded()
        val st = IntArray(1)
        val out = nativeBloodHostCall(
            handle,
            command.toByteArray(StandardCharsets.UTF_8),
            (paramsJson.ifEmpty { "{}" }).toByteArray(StandardCharsets.UTF_8),
            st,
        )
        val body = out?.let { String(it, StandardCharsets.UTF_8) } ?: ""
        return NativeRpcResult(st[0], body)
    }

    fun bloodUiAction(handle: Long, actionJson: String): NativeRpcResult {
        ensureLoaded()
        val st = IntArray(1)
        val out = nativeBloodUiAction(
            handle,
            actionJson.toByteArray(StandardCharsets.UTF_8),
            st,
        )
        val body = out?.let { String(it, StandardCharsets.UTF_8) } ?: ""
        return NativeRpcResult(st[0], body)
    }

    fun bloodUiState(handle: Long): String {
        ensureLoaded()
        val st = IntArray(1)
        val out = nativeBloodUiState(handle, st)
        check(st[0] == STATUS_OK && out != null) { "bloodUiState failed: status=${st[0]}" }
        return String(out, StandardCharsets.UTF_8)
    }

    fun bloodI18nTranslate(locale: String, key: String, count: Long? = null): String {
        ensureLoaded()
        val st = IntArray(1)
        val out = nativeBloodI18nTranslate(
            locale.toByteArray(StandardCharsets.UTF_8),
            key.toByteArray(StandardCharsets.UTF_8),
            count ?: 0L,
            if (count != null) 1 else 0,
            st,
        )
        check(st[0] == STATUS_OK && out != null) { "bloodI18nTranslate failed: status=${st[0]}" }
        return String(out, StandardCharsets.UTF_8)
    }

    fun rustOpenMemory(platform: Int = PLATFORM_ANDROID): Long {
        ensureLoaded()
        val st = IntArray(1)
        val h = nativeRustOpenMemory(platform, st)
        check(st[0] == STATUS_OK && h != 0L) { "rustOpenMemory failed: status=${st[0]}" }
        return h
    }

    fun rustOpenDisk(configDir: String, dataDir: String, platform: Int = PLATFORM_ANDROID): Long {
        ensureLoaded()
        val st = IntArray(1)
        val h = nativeRustOpenDisk(
            configDir.toByteArray(StandardCharsets.UTF_8),
            dataDir.toByteArray(StandardCharsets.UTF_8),
            platform,
            st,
        )
        check(st[0] == STATUS_OK && h != 0L) { "rustOpenDisk failed: status=${st[0]}" }
        return h
    }

    fun rustRpc(handle: Long, method: String, paramsJson: String = "{}"): NativeRpcResult {
        ensureLoaded()
        val st = IntArray(1)
        val out = nativeRustRpcCall(
            handle,
            method.toByteArray(StandardCharsets.UTF_8),
            (paramsJson.ifEmpty { "{}" }).toByteArray(StandardCharsets.UTF_8),
            st,
        )
        val body = out?.let { String(it, StandardCharsets.UTF_8) } ?: ""
        return NativeRpcResult(st[0], body)
    }

    fun rustHostEffect(handle: Long, effectKind: String, payloadJson: String = "{}"): NativeRpcResult {
        ensureLoaded()
        val st = IntArray(1)
        val out = nativeRustHostEffect(
            handle,
            effectKind.toByteArray(StandardCharsets.UTF_8),
            (payloadJson.ifEmpty { "{}" }).toByteArray(StandardCharsets.UTF_8),
            st,
        )
        val body = out?.let { String(it, StandardCharsets.UTF_8) } ?: ""
        return NativeRpcResult(st[0], body)
    }

    fun rustClose(handle: Long) {
        ensureLoaded()
        nativeRustClose(handle)
    }
}
