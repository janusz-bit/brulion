import CBrulionFFI
import Foundation

/// Fixed-width status codes returned by `libbrulion_blood` (`brulion_cabi`).
public enum BrulionStatus: UInt32, Sendable {
    case ok = 0
    case invalidArgument = 1
    case invalidUtf8 = 2
    case rpcError = 3
    case internalError = 4
    case panic = 5
    case bufferTooSmall = 6
    case busy = 7
    case unsupportedPlatform = 8
}

/// Fixed-width platform codes matching `contracts/brulion_ffi.h`.
public enum BrulionPlatform: UInt32, Sendable {
    case linux = 0
    case macOS = 1
    case windows = 2
    case android = 3
    case iOS = 4
    case web = 5

    public static var currentApplePlatform: BrulionPlatform {
        #if os(iOS)
        return .iOS
        #else
        return .macOS
        #endif
    }
}

public enum BrulionBridgeError: Error, LocalizedError, Sendable {
    case ffiStatus(BrulionStatus)
    case rpcError(rawJson: String)
    case invalidUtf8
    case sessionClosed

    public var errorDescription: String? {
        switch self {
        case .ffiStatus(let st):
            return "Brulion C-ABI error (status=\(st.rawValue))"
        case .rpcError(let rawJson):
            return "Brulion RPC error: \(rawJson)"
        case .invalidUtf8:
            return "Brulion C-ABI returned non-UTF8 bytes"
        case .sessionClosed:
            return "Brulion session has already been closed"
        }
    }
}

public struct BrulionRpcResponse: Sendable, Equatable {
    public let status: BrulionStatus
    public let json: String
    public var isRpcError: Bool { status == .rpcError }

    public init(status: BrulionStatus, json: String) {
        self.status = status
        self.json = json
    }
}

/// Honest classification of a Blood RPC or `host_call` boundary response.
/// Never converts unattached runtimes, TLS endpoints, or Rust-TCB crypto into fake success.
public enum BrulionBoundaryOutcome: Sendable, Equatable {
    case succeeded(json: String)
    case delegateRustFfi(rawJson: String)
    case hostTlsRequired(rawJson: String)
    case hostRuntimeRequired(rawJson: String)
    case failed(status: BrulionStatus, rawJson: String)

    public var isSuccess: Bool {
        if case .succeeded = self { return true }
        return false
    }

    public var summaryLabel: String {
        switch self {
        case .succeeded:
            return "OK"
        case .delegateRustFfi:
            return "delegate_rust_ffi"
        case .hostTlsRequired:
            return "host_tls_required"
        case .hostRuntimeRequired:
            return "host_runtime_required"
        case .failed(let status, _):
            return "error(\(status.rawValue))"
        }
    }

    private static let hostRuntimeErrorCodes: [String] = [
        "host_runtime_required",
        "host_llm_provider_required",
        "host_pdf_codec_required",
        "host_image_codec_required",
        "host_sandbox_vm_required",
        "host_pty_required",
        "host_stt_runtime_required",
        "host_process_runtime_required",
        "host_os_adapter_required",
        "webview_retired",
    ]

    private static func matchesErrorCode(_ json: String, _ code: String) -> Bool {
        json.contains("\"error_code\":\"\(code)\"")
            || json.contains("\"error_code\": \"\(code)\"")
    }

    public static func classify(_ response: BrulionRpcResponse) -> BrulionBoundaryOutcome {
        if response.status == .ok {
            if matchesErrorCode(response.json, "host_tls_required") {
                return .hostTlsRequired(rawJson: response.json)
            }
            if hostRuntimeErrorCodes.contains(where: { matchesErrorCode(response.json, $0) }) {
                return .hostRuntimeRequired(rawJson: response.json)
            }
            if matchesErrorCode(response.json, "delegate_rust_ffi") {
                return .delegateRustFfi(rawJson: response.json)
            }
            return .succeeded(json: response.json)
        }
        if response.json.contains("delegate_rust_ffi") {
            return .delegateRustFfi(rawJson: response.json)
        }
        if response.json.contains("host_tls_required") {
            return .hostTlsRequired(rawJson: response.json)
        }
        if hostRuntimeErrorCodes.contains(where: { response.json.contains($0) }) {
            return .hostRuntimeRequired(rawJson: response.json)
        }
        return .failed(status: response.status, rawJson: response.json)
    }
}

/// Thread-safe Swift wrapper managing an opaque `libbrulion_blood` session handle
/// and exposing all 13 canonical `brulion_blood_*` C11 ABI symbols.
public final class BrulionFFIBridge: @unchecked Sendable {
    private static let initialRpcCapacity = 65_536
    private static let maxBufferCapacity = 32 * 1024 * 1024

    private let lock = NSLock()
    private var handle: UInt64
    public let platform: BrulionPlatform

    private init(handle: UInt64, platform: BrulionPlatform) {
        self.handle = handle
        self.platform = platform
    }

    deinit {
        close()
    }

    /// Escapes a Swift `String` as JSON content while keeping valid UTF-8 characters
    /// (including Polish diacritics `ąćęłńóśźż`) intact.
    public static func jsonEscape(_ text: String) -> String {
        var out = String()
        out.reserveCapacity(text.utf8.count)
        for scalar in text.unicodeScalars {
            switch scalar.value {
            case 0x22: out.append("\\\"")
            case 0x5C: out.append("\\\\")
            case 0x08: out.append("\\b")
            case 0x0C: out.append("\\f")
            case 0x0A: out.append("\\n")
            case 0x0D: out.append("\\r")
            case 0x09: out.append("\\t")
            case 0x00..<0x20:
                let hex = String(scalar.value, radix: 16, uppercase: false)
                out.append("\\u" + String(repeating: "0", count: max(0, 4 - hex.count)) + hex)
            default:
                out.unicodeScalars.append(scalar)
            }
        }
        return out
    }

    public static func abiVersion() -> UInt32 {
        brulion_blood_abi_version()
    }

    public static func version() throws -> String {
        try queryTwoPhaseString { ptr, len, needed in
            brulion_blood_version(ptr, len, needed)
        }
    }

    public static func designTokensJson() throws -> String {
        try queryTwoPhaseString { ptr, len, needed in
            brulion_blood_design_tokens_json(ptr, len, needed)
        }
    }

    public static func openMemory(platform: BrulionPlatform = .currentApplePlatform) throws -> BrulionFFIBridge {
        var handle: UInt64 = 0
        let raw = brulion_blood_session_new_memory(platform.rawValue, &handle)
        let st = BrulionStatus(rawValue: raw) ?? .internalError
        guard st == .ok, handle != 0 else {
            throw BrulionBridgeError.ffiStatus(st)
        }
        return BrulionFFIBridge(handle: handle, platform: platform)
    }

    public static func openDisk(
        configDir: String,
        dataDir: String,
        platform: BrulionPlatform = .currentApplePlatform
    ) throws -> BrulionFFIBridge {
        let cfgBytes = Array(configDir.utf8)
        let dataBytes = Array(dataDir.utf8)
        var handle: UInt64 = 0

        let raw: UInt32 = cfgBytes.withUnsafeBufferPointer { cfgBuf in
            dataBytes.withUnsafeBufferPointer { dataBuf in
                brulion_blood_session_new_disk(
                    cfgBuf.baseAddress,
                    cfgBuf.count,
                    dataBuf.baseAddress,
                    dataBuf.count,
                    platform.rawValue,
                    &handle
                )
            }
        }
        let st = BrulionStatus(rawValue: raw) ?? .internalError
        guard st == .ok, handle != 0 else {
            throw BrulionBridgeError.ffiStatus(st)
        }
        return BrulionFFIBridge(handle: handle, platform: platform)
    }

    public func close() {
        lock.lock()
        let h = handle
        handle = 0
        lock.unlock()
        if h != 0 {
            _ = brulion_blood_session_free(h)
        }
    }

    public var isOpen: Bool {
        lock.lock()
        defer { lock.unlock() }
        return handle != 0
    }

    /// Calls one typed JSON-RPC method using a 64 KiB initial buffer with exact two-phase
    /// reallocation whenever the backend replies `BUFFER_TOO_SMALL`.
    public func rpcRaw(method: String, paramsJson: String = "{}") throws -> BrulionRpcResponse {
        lock.lock()
        defer { lock.unlock() }
        guard handle != 0 else {
            throw BrulionBridgeError.sessionClosed
        }

        let methodBytes = Array(method.utf8)
        let paramsBytes = Array((paramsJson.isEmpty ? "{}" : paramsJson).utf8)
        let sessionHandle = handle
        return try Self.executeTwoPhaseResponse(initialCapacity: Self.initialRpcCapacity) { outPtr, outLen, needed in
            methodBytes.withUnsafeBufferPointer { mBuf in
                paramsBytes.withUnsafeBufferPointer { pBuf in
                    brulion_blood_session_rpc_call(
                        sessionHandle,
                        mBuf.baseAddress,
                        mBuf.count,
                        pBuf.baseAddress,
                        pBuf.count,
                        outPtr,
                        outLen,
                        needed
                    )
                }
            }
        }
    }

    public func rpc(method: String, paramsJson: String = "{}") throws -> String {
        let resp = try rpcRaw(method: method, paramsJson: paramsJson)
        if resp.isRpcError {
            throw BrulionBridgeError.rpcError(rawJson: resp.json)
        }
        return resp.json
    }

    /// Two-phase event poll: probes exact size first, then drains the JSON event array.
    public func pollEvents() throws -> String {
        lock.lock()
        defer { lock.unlock() }
        guard handle != 0 else {
            throw BrulionBridgeError.sessionClosed
        }
        let sessionHandle = handle
        let text = try Self.queryTwoPhaseString { ptr, len, needed in
            brulion_blood_session_poll_events(sessionHandle, ptr, len, needed)
        }
        return text.isEmpty ? "[]" : text
    }

    public func persistenceRev() throws -> UInt64 {
        lock.lock()
        defer { lock.unlock() }
        guard handle != 0 else {
            throw BrulionBridgeError.sessionClosed
        }
        var rev: UInt64 = 0
        let raw = brulion_blood_session_persistence_rev(handle, &rev)
        let st = BrulionStatus(rawValue: raw) ?? .internalError
        guard st == .ok else {
            throw BrulionBridgeError.ffiStatus(st)
        }
        return rev
    }

    /// Dispatches one unified host-service command using two-phase sizing.
    public func hostCallRaw(command: String, paramsJson: String = "{}") throws -> BrulionRpcResponse {
        lock.lock()
        defer { lock.unlock() }
        guard handle != 0 else {
            throw BrulionBridgeError.sessionClosed
        }

        let cmdBytes = Array(command.utf8)
        let paramsBytes = Array((paramsJson.isEmpty ? "{}" : paramsJson).utf8)
        let sessionHandle = handle
        return try Self.executeTwoPhaseResponse(initialCapacity: Self.initialRpcCapacity) { outPtr, outLen, needed in
            cmdBytes.withUnsafeBufferPointer { cBuf in
                paramsBytes.withUnsafeBufferPointer { pBuf in
                    brulion_blood_session_host_call(
                        sessionHandle,
                        cBuf.baseAddress,
                        cBuf.count,
                        pBuf.baseAddress,
                        pBuf.count,
                        outPtr,
                        outLen,
                        needed
                    )
                }
            }
        }
    }

    /// Dispatches one platform-neutral UI orchestration action JSON using two-phase sizing.
    public func uiActionRaw(actionJson: String) throws -> BrulionRpcResponse {
        lock.lock()
        defer { lock.unlock() }
        guard handle != 0 else {
            throw BrulionBridgeError.sessionClosed
        }

        let actBytes = Array(actionJson.utf8)
        let sessionHandle = handle
        return try Self.executeTwoPhaseResponse(initialCapacity: Self.initialRpcCapacity) { outPtr, outLen, needed in
            actBytes.withUnsafeBufferPointer { aBuf in
                brulion_blood_session_ui_action(
                    sessionHandle,
                    aBuf.baseAddress,
                    aBuf.count,
                    outPtr,
                    outLen,
                    needed
                )
            }
        }
    }

    /// Serializes the current `UiStateSnapshot` JSON using two-phase sizing.
    public func uiState() throws -> String {
        lock.lock()
        defer { lock.unlock() }
        guard handle != 0 else {
            throw BrulionBridgeError.sessionClosed
        }
        let sessionHandle = handle
        return try Self.queryTwoPhaseString { ptr, len, needed in
            brulion_blood_session_ui_state(sessionHandle, ptr, len, needed)
        }
    }

    /// Looks up a trilingual EN/PL/DE UI string with optional CLDR pluralization.
    public static func i18nTranslate(locale: String, key: String, count: UInt64? = nil) throws -> String {
        let locBytes = Array(locale.utf8)
        let keyBytes = Array(key.utf8)
        let countVal = count ?? 0
        let hasCount: UInt32 = count == nil ? 0 : 1
        return try queryTwoPhaseString { ptr, len, needed in
            locBytes.withUnsafeBufferPointer { lBuf in
                keyBytes.withUnsafeBufferPointer { kBuf in
                    brulion_blood_i18n_translate(
                        lBuf.baseAddress,
                        lBuf.count,
                        kBuf.baseAddress,
                        kBuf.count,
                        countVal,
                        hasCount,
                        ptr,
                        len,
                        needed
                    )
                }
            }
        }
    }

    /// Verifies that `encryption.status` and `lock.status` fail closed with
    /// `STATUS_RPC_ERROR` and `"delegate_rust_ffi"` (hybrid audited Rust TCB invariant).
    public func verifyRustCryptoTcb() -> Bool {
        guard
            let enc = try? rpcRaw(method: "encryption.status", paramsJson: "{}"),
            let lck = try? rpcRaw(method: "lock.status", paramsJson: "{}")
        else {
            return false
        }
        return Self.isFailClosedCryptoResponse(enc) && Self.isFailClosedCryptoResponse(lck)
    }

    public static func isFailClosedCryptoResponse(_ response: BrulionRpcResponse) -> Bool {
        response.status == .rpcError && response.json.contains("delegate_rust_ffi")
    }

    private static func executeTwoPhaseResponse(
        initialCapacity: Int,
        _ call: (UnsafeMutablePointer<UInt8>?, Int, UnsafeMutablePointer<UInt64>) -> UInt32
    ) throws -> BrulionRpcResponse {
        var capacity = max(initialCapacity, 256)
        for _ in 0..<4 {
            var buffer = [UInt8](repeating: 0, count: capacity)
            var needed: UInt64 = 0
            let raw: UInt32 = buffer.withUnsafeMutableBufferPointer { oBuf in
                call(oBuf.baseAddress, oBuf.count, &needed)
            }
            let st = BrulionStatus(rawValue: raw) ?? .internalError
            if st == .bufferTooSmall {
                let req = Int(needed)
                guard req > 0 && req <= maxBufferCapacity else {
                    throw BrulionBridgeError.ffiStatus(.internalError)
                }
                capacity = req
                continue
            }
            if st == .ok || st == .rpcError {
                let count = min(Int(needed), buffer.count)
                guard let text = String(bytes: buffer.prefix(count), encoding: .utf8) else {
                    throw BrulionBridgeError.invalidUtf8
                }
                return BrulionRpcResponse(status: st, json: text)
            }
            throw BrulionBridgeError.ffiStatus(st)
        }
        throw BrulionBridgeError.ffiStatus(.internalError)
    }

    private static func queryTwoPhaseString(
        _ call: (UnsafeMutablePointer<UInt8>?, Int, UnsafeMutablePointer<UInt64>) -> UInt32
    ) throws -> String {
        var needed: UInt64 = 0
        let probeRaw = call(nil, 0, &needed)
        let probeSt = BrulionStatus(rawValue: probeRaw) ?? .internalError
        guard probeSt == .ok || probeSt == .bufferTooSmall else {
            throw BrulionBridgeError.ffiStatus(probeSt)
        }
        let req = Int(needed)
        guard req <= maxBufferCapacity else {
            throw BrulionBridgeError.ffiStatus(.internalError)
        }
        if req == 0 {
            return ""
        }
        var buf = [UInt8](repeating: 0, count: req)
        var needed2: UInt64 = 0
        let readRaw = buf.withUnsafeMutableBufferPointer { ptr in
            call(ptr.baseAddress, req, &needed2)
        }
        let readSt = BrulionStatus(rawValue: readRaw) ?? .internalError
        guard readSt == .ok else {
            throw BrulionBridgeError.ffiStatus(readSt)
        }
        guard let str = String(bytes: buf.prefix(min(Int(needed2), req)), encoding: .utf8) else {
            throw BrulionBridgeError.invalidUtf8
        }
        return str
    }
}
