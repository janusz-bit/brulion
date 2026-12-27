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

public struct BrulionRpcResponse: Sendable {
    public let status: BrulionStatus
    public let json: String
    public var isRpcError: Bool { status == .rpcError }
}

/// Thread-safe Swift wrapper managing an opaque `libbrulion_blood` session handle.
public final class BrulionFFIBridge {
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
        var dummyCfg: UInt8 = 0
        var dummyData: UInt8 = 0
        var handle: UInt64 = 0

        let raw: UInt32 = cfgBytes.withUnsafeBufferPointer { cfgBuf in
            dataBytes.withUnsafeBufferPointer { dataBuf in
                let cfgPtr = cfgBuf.baseAddress ?? UnsafePointer(&dummyCfg)
                let dataPtr = dataBuf.baseAddress ?? UnsafePointer(&dummyData)
                return brulion_blood_session_new_disk(
                    cfgPtr,
                    cfgBuf.count,
                    dataPtr,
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
        var dummyByte: UInt8 = 0
        var capacity = Self.initialRpcCapacity

        for _ in 0..<4 {
            var buffer = [UInt8](repeating: 0, count: capacity)
            var needed: UInt64 = 0
            let raw: UInt32 = methodBytes.withUnsafeBufferPointer { mBuf in
                paramsBytes.withUnsafeBufferPointer { pBuf in
                    buffer.withUnsafeMutableBufferPointer { oBuf in
                        brulion_blood_session_rpc_call(
                            handle,
                            mBuf.baseAddress ?? UnsafePointer(&dummyByte),
                            mBuf.count,
                            pBuf.baseAddress ?? UnsafePointer(&dummyByte),
                            pBuf.count,
                            oBuf.baseAddress,
                            oBuf.count,
                            &needed
                        )
                    }
                }
            }
            let st = BrulionStatus(rawValue: raw) ?? .internalError
            if st == .bufferTooSmall {
                let req = Int(needed)
                guard req > 0 && req <= Self.maxBufferCapacity else {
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

        var dummy: UInt8 = 0
        var needed: UInt64 = 0
        let rawProbe = brulion_blood_session_poll_events(handle, &dummy, 0, &needed)
        let stProbe = BrulionStatus(rawValue: rawProbe) ?? .internalError
        if stProbe == .ok && needed == 0 {
            return "[]"
        }
        guard stProbe == .bufferTooSmall || stProbe == .ok else {
            throw BrulionBridgeError.ffiStatus(stProbe)
        }
        let req = Int(needed)
        guard req <= Self.maxBufferCapacity else {
            throw BrulionBridgeError.ffiStatus(.internalError)
        }

        var buf = [UInt8](repeating: 0, count: max(req, 1))
        var needed2: UInt64 = 0
        let rawRead = buf.withUnsafeMutableBufferPointer { oBuf in
            brulion_blood_session_poll_events(handle, oBuf.baseAddress, req, &needed2)
        }
        let stRead = BrulionStatus(rawValue: rawRead) ?? .internalError
        guard stRead == .ok else {
            throw BrulionBridgeError.ffiStatus(stRead)
        }
        let count = min(Int(needed2), req)
        guard let text = String(bytes: buf.prefix(count), encoding: .utf8) else {
            throw BrulionBridgeError.invalidUtf8
        }
        return text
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

    /// Dispatches one unified host-service command (272 commands) using two-phase sizing.
    public func hostCallRaw(command: String, paramsJson: String = "{}") throws -> BrulionRpcResponse {
        lock.lock()
        defer { lock.unlock() }
        guard handle != 0 else {
            throw BrulionBridgeError.sessionClosed
        }

        let cmdBytes = Array(command.utf8)
        let paramsBytes = Array((paramsJson.isEmpty ? "{}" : paramsJson).utf8)
        var dummyByte: UInt8 = 0
        var capacity = Self.initialRpcCapacity

        for _ in 0..<4 {
            var buffer = [UInt8](repeating: 0, count: capacity)
            var needed: UInt64 = 0
            let raw: UInt32 = cmdBytes.withUnsafeBufferPointer { cBuf in
                paramsBytes.withUnsafeBufferPointer { pBuf in
                    buffer.withUnsafeMutableBufferPointer { oBuf in
                        brulion_blood_session_host_call(
                            handle,
                            cBuf.baseAddress ?? UnsafePointer(&dummyByte),
                            cBuf.count,
                            pBuf.baseAddress ?? UnsafePointer(&dummyByte),
                            pBuf.count,
                            oBuf.baseAddress,
                            oBuf.count,
                            &needed
                        )
                    }
                }
            }
            let st = BrulionStatus(rawValue: raw) ?? .internalError
            if st == .bufferTooSmall {
                let req = Int(needed)
                guard req > 0 && req <= Self.maxBufferCapacity else {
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

    /// Dispatches one platform-neutral UI orchestration action JSON using two-phase sizing.
    public func uiActionRaw(actionJson: String) throws -> BrulionRpcResponse {
        lock.lock()
        defer { lock.unlock() }
        guard handle != 0 else {
            throw BrulionBridgeError.sessionClosed
        }

        let actBytes = Array(actionJson.utf8)
        var dummyByte: UInt8 = 0
        var capacity = Self.initialRpcCapacity

        for _ in 0..<4 {
            var buffer = [UInt8](repeating: 0, count: capacity)
            var needed: UInt64 = 0
            let raw: UInt32 = actBytes.withUnsafeBufferPointer { aBuf in
                buffer.withUnsafeMutableBufferPointer { oBuf in
                    brulion_blood_session_ui_action(
                        handle,
                        aBuf.baseAddress ?? UnsafePointer(&dummyByte),
                        aBuf.count,
                        oBuf.baseAddress,
                        oBuf.count,
                        &needed
                    )
                }
            }
            let st = BrulionStatus(rawValue: raw) ?? .internalError
            if st == .bufferTooSmall {
                let req = Int(needed)
                guard req > 0 && req <= Self.maxBufferCapacity else {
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

    /// Serializes the current `UiStateSnapshot` JSON using two-phase sizing.
    public func uiState() throws -> String {
        lock.lock()
        defer { lock.unlock() }
        guard handle != 0 else {
            throw BrulionBridgeError.sessionClosed
        }
        return try Self.queryTwoPhaseString { ptr, len, needed in
            brulion_blood_session_ui_state(handle, ptr, len, needed)
        }
    }

    /// Looks up a trilingual EN/PL/DE UI string with optional CLDR pluralization.
    public static func i18nTranslate(locale: String, key: String, count: UInt64? = nil) throws -> String {
        let locBytes = Array(locale.utf8)
        let keyBytes = Array(key.utf8)
        var dummyByte: UInt8 = 0
        let countVal = count ?? 0
        let hasCount: UInt32 = count == nil ? 0 : 1
        return try queryTwoPhaseString { ptr, len, needed in
            locBytes.withUnsafeBufferPointer { lBuf in
                keyBytes.withUnsafeBufferPointer { kBuf in
                    brulion_blood_i18n_translate(
                        lBuf.baseAddress ?? UnsafePointer(&dummyByte),
                        lBuf.count,
                        kBuf.baseAddress ?? UnsafePointer(&dummyByte),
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
        return enc.status == .rpcError
            && enc.json.contains("delegate_rust_ffi")
            && lck.status == .rpcError
            && lck.json.contains("delegate_rust_ffi")
    }

    private static func queryTwoPhaseString(
        _ call: (UnsafeMutablePointer<UInt8>?, Int, UnsafeMutablePointer<UInt64>) -> UInt32
    ) throws -> String {
        var dummy: UInt8 = 0
        var needed: UInt64 = 0
        let probeRaw = call(&dummy, 0, &needed)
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
