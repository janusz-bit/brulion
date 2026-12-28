import CBrulionFFI
import Foundation

#if canImport(Darwin)
import Darwin
#elseif canImport(Glibc)
import Glibc
#endif

/// Target backend selected by `BrulionHybridRouter` for each JSON-RPC method.
public enum BrulionBackendRoute: String, Sendable, Equatable {
    /// Routed to the formally verified Blood engine (`libbrulion_blood.a`).
    case bloodCore
    /// Routed strictly to audited Rust FFI (`libbrulion_platform_ffi.{dylib,so}`),
    /// or failed closed with `delegate_rust_ffi` when Rust FFI is not loaded.
    case auditedRustCrypto
}

/// Errors thrown while dynamically binding or invoking audited Rust FFI (`contracts/brulion_ffi.h`).
public enum BrulionHybridRouterError: Error, LocalizedError, Sendable, Equatable {
    case libraryLoadFailed(path: String, reason: String)
    case missingSymbol(String)
    case abiMismatch(expected: UInt32, actual: UInt32)
    case rustSessionOpenFailed(status: BrulionStatus)
    case rustSessionClosed
    case rustBackendNotLoaded
    case invalidUtf8

    public var errorDescription: String? {
        switch self {
        case .libraryLoadFailed(let path, let reason):
            return "Failed to load audited Rust FFI library at '\(path)': \(reason)"
        case .missingSymbol(let name):
            return "Audited Rust FFI library is missing required C ABI symbol '\(name)'"
        case .abiMismatch(let expected, let actual):
            return "Audited Rust FFI ABI version mismatch (expected=\(expected), actual=\(actual))"
        case .rustSessionOpenFailed(let status):
            return "Failed to open audited Rust FFI session (status=\(status.rawValue))"
        case .rustSessionClosed:
            return "Audited Rust FFI session has already been closed"
        case .rustBackendNotLoaded:
            return "Audited Rust FFI backend is not attached (delegate_rust_ffi)"
        case .invalidUtf8:
            return "Audited Rust FFI returned invalid UTF-8 bytes"
        }
    }
}

/// Exact `@convention(c)` function signatures matching `contracts/brulion_ffi.h`.
private typealias BrulionFfiAbiVersionFn = @convention(c) () -> UInt32
private typealias BrulionBytesFreeFn = @convention(c) (BrulionBytes) -> Void
private typealias BrulionSessionNewMemoryFn = @convention(c) (
    UInt32,
    UnsafeMutablePointer<OpaquePointer?>?
) -> UInt32
private typealias BrulionSessionNewFn = @convention(c) (
    UnsafePointer<UInt8>?,
    Int,
    UnsafePointer<UInt8>?,
    Int,
    UInt32,
    UnsafeMutablePointer<OpaquePointer?>?
) -> UInt32
private typealias BrulionSessionFreeFn = @convention(c) (OpaquePointer?) -> Void
private typealias BrulionSessionRpcCallFn = @convention(c) (
    OpaquePointer?,
    UnsafePointer<UInt8>?,
    Int,
    UnsafePointer<UInt8>?,
    Int,
    UnsafeMutablePointer<BrulionBytes>?
) -> UInt32

/// RAII wrapper owning a `dlopen` handle and an optional `BrulionSession *` from
/// `libbrulion_platform_ffi.{dylib,so}`. Frees the session BEFORE calling `dlclose`.
private final class RustFfiRuntime {
    private let stateLock = NSLock()
    private let libraryHandle: UnsafeMutableRawPointer
    private let bytesFreeFn: BrulionBytesFreeFn
    private let sessionFreeFn: BrulionSessionFreeFn
    private var session: OpaquePointer?
    private let sessionRpcCallFn: BrulionSessionRpcCallFn

    let libraryPath: String
    let abiVersion: UInt32

    init(
        libraryPath: String,
        configDir: String?,
        dataDir: String?,
        platform: BrulionPlatform
    ) throws {
        guard let handle = dlopen(libraryPath, RTLD_NOW | RTLD_LOCAL) else {
            let reason = dlerror().map { String(cString: $0) } ?? "unknown dlopen error"
            throw BrulionHybridRouterError.libraryLoadFailed(path: libraryPath, reason: reason)
        }
        var ownershipTransferred = false
        defer {
            if !ownershipTransferred {
                _ = dlclose(handle)
            }
        }

        guard let abiSym = dlsym(handle, "brulion_ffi_abi_version") else {
            throw BrulionHybridRouterError.missingSymbol("brulion_ffi_abi_version")
        }
        guard let freeBytesSym = dlsym(handle, "brulion_bytes_free") else {
            throw BrulionHybridRouterError.missingSymbol("brulion_bytes_free")
        }
        guard let newMemSym = dlsym(handle, "brulion_session_new_memory") else {
            throw BrulionHybridRouterError.missingSymbol("brulion_session_new_memory")
        }
        guard let newDiskSym = dlsym(handle, "brulion_session_new") else {
            throw BrulionHybridRouterError.missingSymbol("brulion_session_new")
        }
        guard let freeSessSym = dlsym(handle, "brulion_session_free") else {
            throw BrulionHybridRouterError.missingSymbol("brulion_session_free")
        }
        guard let rpcCallSym = dlsym(handle, "brulion_session_rpc_call") else {
            throw BrulionHybridRouterError.missingSymbol("brulion_session_rpc_call")
        }

        let resolvedAbi = unsafeBitCast(abiSym, to: BrulionFfiAbiVersionFn.self)
        let resolvedFreeBytes = unsafeBitCast(freeBytesSym, to: BrulionBytesFreeFn.self)
        let resolvedNewMem = unsafeBitCast(newMemSym, to: BrulionSessionNewMemoryFn.self)
        let resolvedNewDisk = unsafeBitCast(newDiskSym, to: BrulionSessionNewFn.self)
        let resolvedFreeSess = unsafeBitCast(freeSessSym, to: BrulionSessionFreeFn.self)
        let resolvedRpcCall = unsafeBitCast(rpcCallSym, to: BrulionSessionRpcCallFn.self)

        let expectedAbi = UInt32(BRULION_RUST_FFI_ABI_VERSION)
        let actualAbi = resolvedAbi()
        guard actualAbi == expectedAbi else {
            throw BrulionHybridRouterError.abiMismatch(expected: expectedAbi, actual: actualAbi)
        }

        var createdSession: OpaquePointer?
        let openRaw: UInt32
        if configDir == nil && dataDir == nil {
            openRaw = resolvedNewMem(platform.rawValue, &createdSession)
        } else {
            let cfgBytes = Array((configDir ?? "").utf8)
            let dataBytes = Array((dataDir ?? "").utf8)
            openRaw = cfgBytes.withUnsafeBufferPointer { cfgBuf in
                dataBytes.withUnsafeBufferPointer { dataBuf in
                    resolvedNewDisk(
                        cfgBuf.baseAddress,
                        cfgBuf.count,
                        dataBuf.baseAddress,
                        dataBuf.count,
                        platform.rawValue,
                        &createdSession
                    )
                }
            }
        }

        let openStatus = BrulionStatus(rawValue: openRaw) ?? .internalError
        guard openStatus == .ok, let validSession = createdSession else {
            throw BrulionHybridRouterError.rustSessionOpenFailed(status: openStatus)
        }

        self.libraryHandle = handle
        self.bytesFreeFn = resolvedFreeBytes
        self.sessionFreeFn = resolvedFreeSess
        self.sessionRpcCallFn = resolvedRpcCall
        self.session = validSession
        self.libraryPath = libraryPath
        self.abiVersion = actualAbi
        ownershipTransferred = true
    }

    deinit {
        if let sess = session {
            sessionFreeFn(sess)
            session = nil
        }
        _ = dlclose(libraryHandle)
    }

    var isSessionOpen: Bool {
        stateLock.lock()
        defer { stateLock.unlock() }
        return session != nil
    }

    func closeSession() {
        stateLock.lock()
        let sess = session
        session = nil
        stateLock.unlock()
        if let sess {
            sessionFreeFn(sess)
        }
    }

    func rpcCall(method: String, paramsJson: String) throws -> BrulionRpcResponse {
        stateLock.lock()
        defer { stateLock.unlock() }
        guard let sess = session else {
            throw BrulionHybridRouterError.rustSessionClosed
        }
        let methodBytes = Array(method.utf8)
        let effectiveParams = paramsJson.isEmpty ? "{}" : paramsJson
        let paramsBytes = Array(effectiveParams.utf8)

        var outBytes = BrulionBytes(ptr: nil, len: 0, cap: 0)
        defer {
            bytesFreeFn(outBytes)
        }

        let rawStatus: UInt32 = methodBytes.withUnsafeBufferPointer { mBuf in
            paramsBytes.withUnsafeBufferPointer { pBuf in
                sessionRpcCallFn(
                    sess,
                    mBuf.baseAddress,
                    mBuf.count,
                    pBuf.baseAddress,
                    pBuf.count,
                    &outBytes
                )
            }
        }

        let status = BrulionStatus(rawValue: rawStatus) ?? .internalError
        if outBytes.len == 0 {
            return BrulionRpcResponse(status: status, json: "")
        }
        guard let ptr = outBytes.ptr else {
            throw BrulionHybridRouterError.invalidUtf8
        }
        let copied = Data(bytes: ptr, count: outBytes.len)
        guard let text = String(data: copied, encoding: .utf8) else {
            throw BrulionHybridRouterError.invalidUtf8
        }
        return BrulionRpcResponse(status: status, json: text)
    }
}

/// Dynamic dual-backend router combining the Blood engine (`libbrulion_blood.a`)
/// with an optionally loaded audited Rust Crypto TCB (`libbrulion_platform_ffi.{dylib,so}`).
///
/// Security invariant:
/// - ALL 12 `encryption.*` and `lock.*` RPCs (and any future method in those namespaces)
///   are routed STRICTLY to the audited Rust FFI backend when loaded.
/// - When Rust FFI is not attached, crypto RPCs fail closed with `STATUS_RPC_ERROR` and
///   `"delegate_rust_ffi"` — Blood is NEVER called for cryptography.
/// - No hard link dependency is added on `libbrulion_platform_ffi`, so macOS/iOS builds
///   succeed cleanly when only `libbrulion_blood.a` is present.
public final class BrulionHybridRouter: @unchecked Sendable {
    public static let rustLibEnvVar = "BRULION_RUST_FFI_LIB"
    /// Matches `BRULION_HYBRID_MAX_PAYLOAD_BYTES` (4 MiB) in the C hybrid adapter.
    public static let maxCryptoPayloadBytes = 4 * 1024 * 1024

    /// All 12 canonical `encryption.*` (7) and `lock.*` (5) RPC methods from `contracts/rpc-contract.v1.json`.
    public static let auditedRustCryptoMethods: [String] = [
        "encryption.status",
        "encryption.unlockNote",
        "encryption.lockNote",
        "encryption.encryptNote",
        "encryption.decryptNotePermanently",
        "encryption.encryptInline",
        "encryption.decryptInline",
        "lock.status",
        "lock.unlock",
        "lock.lock",
        "lock.configure",
        "lock.activity",
    ]

    private let lock = NSLock()
    private var bloodBridge: BrulionFFIBridge?
    private var rustRuntime: RustFfiRuntime?

    /// Creates a Blood-only (or unattached) router that fails closed with `delegate_rust_ffi`
    /// for every `encryption.*` and `lock.*` RPC.
    public init(bloodBridge: BrulionFFIBridge? = nil) {
        self.bloodBridge = bloodBridge
        self.rustRuntime = nil
    }

    private init(bloodBridge: BrulionFFIBridge?, rustRuntime: RustFfiRuntime) {
        self.bloodBridge = bloodBridge
        self.rustRuntime = rustRuntime
    }

    /// Loads audited Rust `libbrulion_platform_ffi.{dylib,so}` dynamically via `dlopen`/`dlsym`.
    public static func loadRust(
        libraryPath: String,
        configDir: String? = nil,
        dataDir: String? = nil,
        platform: BrulionPlatform = .currentApplePlatform,
        bloodBridge: BrulionFFIBridge? = nil
    ) throws -> BrulionHybridRouter {
        let runtime = try RustFfiRuntime(
            libraryPath: libraryPath,
            configDir: configDir,
            dataDir: dataDir,
            platform: platform
        )
        return BrulionHybridRouter(bloodBridge: bloodBridge, rustRuntime: runtime)
    }

    /// Loads audited Rust FFI from `BRULION_RUST_FFI_LIB` when set to a non-empty path;
    /// otherwise returns an unattached fail-closed router.
    public static func fromEnvironment(
        bloodBridge: BrulionFFIBridge? = nil,
        platform: BrulionPlatform = .currentApplePlatform
    ) throws -> BrulionHybridRouter {
        let raw = ProcessInfo.processInfo.environment[rustLibEnvVar] ?? ""
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            return BrulionHybridRouter(bloodBridge: bloodBridge)
        }
        return try loadRust(
            libraryPath: trimmed,
            platform: platform,
            bloodBridge: bloodBridge
        )
    }

    /// Classifies an RPC method after trimming whitespace so padded names cannot bypass TCB routing.
    public static func classifyRoute(method: String) -> BrulionBackendRoute {
        let trimmed = method.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.hasPrefix("encryption.") || trimmed.hasPrefix("lock.") {
            return .auditedRustCrypto
        }
        return .bloodCore
    }

    public static func requiresRustCryptoTcb(_ method: String) -> Bool {
        classifyRoute(method: method) == .auditedRustCrypto
    }

    public var isRustFfiLoaded: Bool {
        lock.lock()
        defer { lock.unlock() }
        return rustRuntime?.isSessionOpen ?? false
    }

    public var loadedRustLibraryPath: String? {
        lock.lock()
        defer { lock.unlock() }
        return rustRuntime?.libraryPath
    }

    public var loadedRustAbiVersion: UInt32? {
        lock.lock()
        defer { lock.unlock() }
        return rustRuntime?.abiVersion
    }

    public func setBloodBridge(_ bridge: BrulionFFIBridge?) {
        lock.lock()
        self.bloodBridge = bridge
        lock.unlock()
    }

    /// Dynamically loads and attaches audited Rust FFI onto this router instance.
    public func attachRust(
        libraryPath: String,
        configDir: String? = nil,
        dataDir: String? = nil,
        platform: BrulionPlatform = .currentApplePlatform
    ) throws {
        let runtime = try RustFfiRuntime(
            libraryPath: libraryPath,
            configDir: configDir,
            dataDir: dataDir,
            platform: platform
        )
        lock.lock()
        self.rustRuntime?.closeSession()
        self.rustRuntime = runtime
        lock.unlock()
    }

    /// Releases the audited Rust session handle and drops the dynamic library reference (`dlclose` via `deinit`).
    public func detachRust() {
        lock.lock()
        let old = self.rustRuntime
        self.rustRuntime = nil
        lock.unlock()
        old?.closeSession()
    }

    /// Dispatches an RPC strictly according to its TCB route:
    /// - `encryption.*` / `lock.*` -> audited Rust FFI when loaded, else fail-closed `delegate_rust_ffi`
    ///   (NEVER dispatched to Blood).
    /// - Everything else -> Blood core session.
    public func rpcRaw(method: String, paramsJson: String = "{}") throws -> BrulionRpcResponse {
        let trimmed = method.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            return BrulionRpcResponse(
                status: .invalidArgument,
                json: "{\"ok\":false,\"error_code\":\"invalid_argument\",\"message\":\"RPC method name cannot be empty\"}"
            )
        }
        let payload = paramsJson.isEmpty ? "{}" : paramsJson
        if Self.requiresRustCryptoTcb(trimmed) {
            if payload.utf8.count > Self.maxCryptoPayloadBytes {
                return BrulionRpcResponse(
                    status: .invalidArgument,
                    json: "{\"ok\":false,\"error_code\":\"invalid_argument\",\"message\":\"Crypto RPC payload exceeds 4 MiB limit\"}"
                )
            }
            lock.lock()
            let runtime = self.rustRuntime
            lock.unlock()
            guard let runtime, runtime.isSessionOpen else {
                let escMethod = BrulionFFIBridge.jsonEscape(trimmed)
                return BrulionRpcResponse(
                    status: .rpcError,
                    json: "{\"ok\":false,\"error_code\":\"delegate_rust_ffi\",\"message\":\"Audited Rust FFI backend is not attached for \(escMethod)\"}"
                )
            }
            return try runtime.rpcCall(method: trimmed, paramsJson: payload)
        }

        lock.lock()
        let blood = self.bloodBridge
        lock.unlock()
        guard let blood else {
            throw BrulionBridgeError.sessionClosed
        }
        return try blood.rpcRaw(method: trimmed, paramsJson: payload)
    }

    /// Invokes a JSON-RPC directly on the loaded audited Rust FFI session (for example,
    /// creating a Rust vault/note prior to an E2EE round-trip test).
    public func callRustRaw(method: String, paramsJson: String = "{}") throws -> BrulionRpcResponse {
        let trimmed = method.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            return BrulionRpcResponse(
                status: .invalidArgument,
                json: "{\"ok\":false,\"error_code\":\"invalid_argument\",\"message\":\"RPC method name cannot be empty\"}"
            )
        }
        let payload = paramsJson.isEmpty ? "{}" : paramsJson
        if Self.requiresRustCryptoTcb(trimmed) && payload.utf8.count > Self.maxCryptoPayloadBytes {
            return BrulionRpcResponse(
                status: .invalidArgument,
                json: "{\"ok\":false,\"error_code\":\"invalid_argument\",\"message\":\"Crypto RPC payload exceeds 4 MiB limit\"}"
            )
        }
        lock.lock()
        let runtime = self.rustRuntime
        lock.unlock()
        guard let runtime, runtime.isSessionOpen else {
            throw BrulionHybridRouterError.rustBackendNotLoaded
        }
        return try runtime.rpcCall(method: trimmed, paramsJson: payload)
    }

    public func rpc(method: String, paramsJson: String = "{}") throws -> String {
        let resp = try rpcRaw(method: method, paramsJson: paramsJson)
        if resp.isRpcError {
            throw BrulionBridgeError.rpcError(rawJson: resp.json)
        }
        if resp.status != .ok {
            throw BrulionBridgeError.ffiStatus(resp.status)
        }
        return resp.json
    }

    public func rpcOutcome(method: String, paramsJson: String = "{}") -> BrulionBoundaryOutcome {
        do {
            let resp = try rpcRaw(method: method, paramsJson: paramsJson)
            return BrulionBoundaryOutcome.classify(resp)
        } catch {
            return .failed(status: .internalError, rawJson: error.localizedDescription)
        }
    }
}
