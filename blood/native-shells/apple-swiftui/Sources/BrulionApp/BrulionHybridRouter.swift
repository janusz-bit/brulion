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
    /// Routed strictly to audited Rust FFI (`libbrulion_platform_ffi.{dylib,so}` or
    /// statically linked `BrulionFFI.xcframework` on iOS), or failed closed with
    /// `delegate_rust_ffi` when Rust FFI is not loaded.
    case auditedRustCrypto
}

/// How the audited Rust FFI runtime symbols were resolved into the current process.
public enum BrulionRustLinkMode: String, Sendable, Equatable {
    /// Dynamically loaded from `libbrulion_platform_ffi.{dylib,so}` via `dlopen`/`dlsym`.
    case dynamicLibrary
    /// Statically linked into the app / `BrulionFFI.xcframework` and resolved via `RTLD_DEFAULT`.
    case staticLinked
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
private typealias BrulionSessionHostEffectCFn = @convention(c) (
    OpaquePointer?,
    UnsafePointer<UInt8>?,
    Int,
    UnsafePointer<UInt8>?,
    Int,
    UnsafeMutablePointer<BrulionBytes>?
) -> UInt32

/// RAII wrapper owning an optional `dlopen` handle and a `BrulionSession *` from
/// `libbrulion_platform_ffi.{dylib,so}` (dynamic) or statically linked `BrulionFFI.xcframework`
/// (`RTLD_DEFAULT` on iOS/macOS). Frees the session BEFORE calling `dlclose` when owned.
private final class RustFfiRuntime {
    private let stateLock = NSLock()
    private let libraryHandle: UnsafeMutableRawPointer?
    private let ownsLibraryHandle: Bool
    private let bytesFreeFn: BrulionBytesFreeFn
    private let sessionFreeFn: BrulionSessionFreeFn
    private var session: OpaquePointer?
    private let sessionRpcCallFn: BrulionSessionRpcCallFn
    private let sessionHostEffectFn: BrulionSessionHostEffectCFn

    let libraryPath: String
    let linkMode: BrulionRustLinkMode
    let abiVersion: UInt32

    /// Platform `RTLD_DEFAULT` handle for resolving statically linked symbols in the current
    /// executable / `BrulionFFI.xcframework` without loading an external `.dylib` file.
    /// Swift's Clang importer does not import Darwin's `((void *)-2)` pointer-cast macro,
    /// so we construct the exact handle explicitly.
    private static var defaultStaticLookupHandle: UnsafeMutableRawPointer? {
        #if canImport(Darwin)
        return UnsafeMutableRawPointer(bitPattern: -2)
        #else
        return nil
        #endif
    }

    static func hasStaticLinkedSymbols() -> Bool {
        if dlsym(defaultStaticLookupHandle, "brulion_ffi_abi_version") != nil {
            return true
        }
        if let mainHandle = dlopen(nil, RTLD_NOW) {
            let found = dlsym(mainHandle, "brulion_ffi_abi_version") != nil
            _ = dlclose(mainHandle)
            return found
        }
        return false
    }

    convenience init(
        libraryPath: String,
        configDir: String?,
        dataDir: String?,
        platform: BrulionPlatform
    ) throws {
        guard let handle = dlopen(libraryPath, RTLD_NOW | RTLD_LOCAL) else {
            let reason = dlerror().map { String(cString: $0) } ?? "unknown dlopen error"
            throw BrulionHybridRouterError.libraryLoadFailed(path: libraryPath, reason: reason)
        }
        try self.init(
            lookupHandle: handle,
            ownsHandle: true,
            libraryPath: libraryPath,
            linkMode: .dynamicLibrary,
            configDir: configDir,
            dataDir: dataDir,
            platform: platform
        )
    }

    /// Resolves audited Rust FFI symbols statically linked into the current process image
    /// (such as iOS `BrulionFFI.xcframework` combining `libbrulion_blood.a` + `libbrulion_platform_ffi.a`)
    /// via `RTLD_DEFAULT`, falling back to `dlopen(nil, RTLD_NOW)` if needed.
    convenience init(
        staticLinkedWithConfigDir configDir: String?,
        dataDir: String?,
        platform: BrulionPlatform
    ) throws {
        let rtldDefault = Self.defaultStaticLookupHandle
        if dlsym(rtldDefault, "brulion_ffi_abi_version") != nil {
            try self.init(
                lookupHandle: rtldDefault,
                ownsHandle: false,
                libraryPath: BrulionHybridRouter.staticLinkedSentinelPath,
                linkMode: .staticLinked,
                configDir: configDir,
                dataDir: dataDir,
                platform: platform
            )
            return
        }
        if let mainHandle = dlopen(nil, RTLD_NOW) {
            if dlsym(mainHandle, "brulion_ffi_abi_version") != nil {
                try self.init(
                    lookupHandle: mainHandle,
                    ownsHandle: true,
                    libraryPath: BrulionHybridRouter.staticLinkedSentinelPath,
                    linkMode: .staticLinked,
                    configDir: configDir,
                    dataDir: dataDir,
                    platform: platform
                )
                return
            }
            _ = dlclose(mainHandle)
        }
        throw BrulionHybridRouterError.missingSymbol("brulion_ffi_abi_version")
    }

    private init(
        lookupHandle: UnsafeMutableRawPointer?,
        ownsHandle: Bool,
        libraryPath: String,
        linkMode: BrulionRustLinkMode,
        configDir: String?,
        dataDir: String?,
        platform: BrulionPlatform
    ) throws {
        var ownershipTransferred = false
        defer {
            if ownsHandle, !ownershipTransferred, let handle = lookupHandle {
                _ = dlclose(handle)
            }
        }

        guard let abiSym = dlsym(lookupHandle, "brulion_ffi_abi_version") else {
            throw BrulionHybridRouterError.missingSymbol("brulion_ffi_abi_version")
        }
        guard let freeBytesSym = dlsym(lookupHandle, "brulion_bytes_free") else {
            throw BrulionHybridRouterError.missingSymbol("brulion_bytes_free")
        }
        guard let newMemSym = dlsym(lookupHandle, "brulion_session_new_memory") else {
            throw BrulionHybridRouterError.missingSymbol("brulion_session_new_memory")
        }
        guard let newDiskSym = dlsym(lookupHandle, "brulion_session_new") else {
            throw BrulionHybridRouterError.missingSymbol("brulion_session_new")
        }
        guard let freeSessSym = dlsym(lookupHandle, "brulion_session_free") else {
            throw BrulionHybridRouterError.missingSymbol("brulion_session_free")
        }
        guard let rpcCallSym = dlsym(lookupHandle, "brulion_session_rpc_call") else {
            throw BrulionHybridRouterError.missingSymbol("brulion_session_rpc_call")
        }
        guard let hostEffectSym = dlsym(lookupHandle, "brulion_session_host_effect") else {
            throw BrulionHybridRouterError.missingSymbol("brulion_session_host_effect")
        }

        let resolvedAbi = unsafeBitCast(abiSym, to: BrulionFfiAbiVersionFn.self)
        let resolvedFreeBytes = unsafeBitCast(freeBytesSym, to: BrulionBytesFreeFn.self)
        let resolvedNewMem = unsafeBitCast(newMemSym, to: BrulionSessionNewMemoryFn.self)
        let resolvedNewDisk = unsafeBitCast(newDiskSym, to: BrulionSessionNewFn.self)
        let resolvedFreeSess = unsafeBitCast(freeSessSym, to: BrulionSessionFreeFn.self)
        let resolvedRpcCall = unsafeBitCast(rpcCallSym, to: BrulionSessionRpcCallFn.self)
        let resolvedHostEffect = unsafeBitCast(hostEffectSym, to: BrulionSessionHostEffectCFn.self)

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

        self.libraryHandle = lookupHandle
        self.ownsLibraryHandle = ownsHandle
        self.bytesFreeFn = resolvedFreeBytes
        self.sessionFreeFn = resolvedFreeSess
        self.sessionRpcCallFn = resolvedRpcCall
        self.sessionHostEffectFn = resolvedHostEffect
        self.session = validSession
        self.libraryPath = libraryPath
        self.linkMode = linkMode
        self.abiVersion = actualAbi
        ownershipTransferred = true
    }

    deinit {
        if let sess = session {
            sessionFreeFn(sess)
            session = nil
        }
        if ownsLibraryHandle, let handle = libraryHandle {
            _ = dlclose(handle)
        }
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
        try invokeByteSliceCall(
            first: method,
            second: paramsJson.isEmpty ? "{}" : paramsJson,
            call: sessionRpcCallFn
        )
    }

    func hostEffect(effectKind: String, payloadJson: String) throws -> BrulionRpcResponse {
        try invokeByteSliceCall(
            first: effectKind,
            second: payloadJson.isEmpty ? "{}" : payloadJson,
            call: sessionHostEffectFn
        )
    }

    private func invokeByteSliceCall(
        first: String,
        second: String,
        call: @convention(c) (
            OpaquePointer?,
            UnsafePointer<UInt8>?,
            Int,
            UnsafePointer<UInt8>?,
            Int,
            UnsafeMutablePointer<BrulionBytes>?
        ) -> UInt32
    ) throws -> BrulionRpcResponse {
        stateLock.lock()
        defer { stateLock.unlock() }
        guard let sess = session else {
            throw BrulionHybridRouterError.rustSessionClosed
        }
        let firstBytes = Array(first.utf8)
        let secondBytes = Array(second.utf8)

        var outBytes = BrulionBytes(ptr: nil, len: 0, cap: 0)
        defer {
            bytesFreeFn(outBytes)
        }

        let rawStatus: UInt32 = firstBytes.withUnsafeBufferPointer { fBuf in
            secondBytes.withUnsafeBufferPointer { sBuf in
                call(
                    sess,
                    fBuf.baseAddress,
                    fBuf.count,
                    sBuf.baseAddress,
                    sBuf.count,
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
    /// Relative bundle location inside `Brulion.app/Contents/MacOS/BrulionApp`.
    public static let bundledRustLibRelativePath = "../Frameworks/libbrulion_platform_ffi.dylib"
    /// Sentinel path reported when Rust FFI symbols are resolved from a statically linked
    /// `BrulionFFI.xcframework` binary via `RTLD_DEFAULT`.
    public static let staticLinkedSentinelPath = "<static-linked:RTLD_DEFAULT>"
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

    /// All 10 canonical `HostEffect` boundaries documented in `contracts/brulion_ffi.h`.
    public static let canonicalHostEffectKinds: [String] = [
        "host_sandbox_vm_required",
        "host_pdf_codec_required",
        "host_image_codec_required",
        "host_tls_required",
        "host_process_runtime_required",
        "host_os_adapter_required",
        "host_pty_required",
        "host_stt_runtime_required",
        "host_llm_provider_required",
        "delegate_rust_ffi",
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

    /// Resolves audited Rust FFI symbols statically linked into the running process image
    /// (for iOS / macOS `BrulionFFI.xcframework` static linking via `RTLD_DEFAULT`).
    public static func loadStaticLinkedRust(
        configDir: String? = nil,
        dataDir: String? = nil,
        platform: BrulionPlatform = .currentApplePlatform,
        bloodBridge: BrulionFFIBridge? = nil
    ) throws -> BrulionHybridRouter {
        let runtime = try RustFfiRuntime(
            staticLinkedWithConfigDir: configDir,
            dataDir: dataDir,
            platform: platform
        )
        return BrulionHybridRouter(bloodBridge: bloodBridge, rustRuntime: runtime)
    }

    /// Auto-discovers `../Frameworks/libbrulion_platform_ffi.dylib` relative to
    /// `Bundle.main.executableURL` (primary) or `CommandLine.arguments[0]` (fallback).
    public static func discoverBundledRustLibraryPath(
        executableURL: URL? = Bundle.main.executableURL,
        argv0: String? = CommandLine.arguments.first,
        fileManager: FileManager = .default
    ) -> String? {
        var candidates: [URL] = []
        if let executableURL {
            candidates.append(bundledCandidate(forExecutable: executableURL))
        }
        if let argv0, !argv0.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            let trimmed = argv0.trimmingCharacters(in: .whitespacesAndNewlines)
            let execURL: URL
            if trimmed.hasPrefix("/") {
                execURL = URL(fileURLWithPath: trimmed)
            } else {
                let cwdURL = URL(fileURLWithPath: fileManager.currentDirectoryPath, isDirectory: true)
                execURL = cwdURL.appendingPathComponent(trimmed)
            }
            candidates.append(bundledCandidate(forExecutable: execURL))
        }
        for candidate in candidates {
            let path = candidate.standardizedFileURL.path
            if fileManager.fileExists(atPath: path) {
                return path
            }
        }
        return nil
    }

    private static func bundledCandidate(forExecutable executableURL: URL) -> URL {
        executableURL
            .resolvingSymlinksInPath()
            .deletingLastPathComponent()
            .appendingPathComponent(bundledRustLibRelativePath)
            .standardizedFileURL
    }

    /// Loads audited Rust FFI from `BRULION_RUST_FFI_LIB` when set to a non-empty path;
    /// on iOS resolves statically linked `BrulionFFI.xcframework` symbols via `RTLD_DEFAULT`;
    /// on macOS auto-discovers `../Frameworks/libbrulion_platform_ffi.dylib` (falling back to
    /// statically linked in-process symbols if linked); otherwise returns an unattached
    /// fail-closed router.
    public static func fromEnvironment(
        bloodBridge: BrulionFFIBridge? = nil,
        configDir: String? = nil,
        dataDir: String? = nil,
        platform: BrulionPlatform = .currentApplePlatform,
        environment: [String: String] = ProcessInfo.processInfo.environment,
        executableURL: URL? = Bundle.main.executableURL,
        argv0: String? = CommandLine.arguments.first
    ) throws -> BrulionHybridRouter {
        let raw = environment[rustLibEnvVar] ?? ""
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        if !trimmed.isEmpty {
            return try loadRust(
                libraryPath: trimmed,
                configDir: configDir,
                dataDir: dataDir,
                platform: platform,
                bloodBridge: bloodBridge
            )
        }
        #if os(iOS)
        if RustFfiRuntime.hasStaticLinkedSymbols() {
            return try loadStaticLinkedRust(
                configDir: configDir,
                dataDir: dataDir,
                platform: platform,
                bloodBridge: bloodBridge
            )
        }
        #else
        if let bundledPath = discoverBundledRustLibraryPath(
            executableURL: executableURL,
            argv0: argv0
        ) {
            return try loadRust(
                libraryPath: bundledPath,
                configDir: configDir,
                dataDir: dataDir,
                platform: platform,
                bloodBridge: bloodBridge
            )
        }
        if RustFfiRuntime.hasStaticLinkedSymbols() {
            return try loadStaticLinkedRust(
                configDir: configDir,
                dataDir: dataDir,
                platform: platform,
                bloodBridge: bloodBridge
            )
        }
        #endif
        return BrulionHybridRouter(bloodBridge: bloodBridge)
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

    public var isRustStaticLinked: Bool {
        lock.lock()
        defer { lock.unlock() }
        return rustRuntime?.isSessionOpen == true && rustRuntime?.linkMode == .staticLinked
    }

    public var rustLinkMode: BrulionRustLinkMode? {
        lock.lock()
        defer { lock.unlock() }
        guard rustRuntime?.isSessionOpen == true else { return nil }
        return rustRuntime?.linkMode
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

    /// Resolves and attaches statically linked audited Rust FFI (`BrulionFFI.xcframework` / `RTLD_DEFAULT`).
    public func attachStaticLinkedRust(
        configDir: String? = nil,
        dataDir: String? = nil,
        platform: BrulionPlatform = .currentApplePlatform
    ) throws {
        let runtime = try RustFfiRuntime(
            staticLinkedWithConfigDir: configDir,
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

    /// Executes an audited native `HostEffect` strictly through `brulion_session_host_effect`
    /// on the loaded Rust FFI session. Fails closed with `STATUS_RPC_ERROR` and
    /// `"delegate_rust_ffi"` when Rust FFI is not attached.
    public func hostEffectRaw(effectKind: String, payloadJson: String = "{}") throws -> BrulionRpcResponse {
        let trimmed = effectKind.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            return BrulionRpcResponse(
                status: .invalidArgument,
                json: "{\"ok\":false,\"error_code\":\"invalid_argument\",\"message\":\"HostEffect kind cannot be empty\"}"
            )
        }
        let payload = payloadJson.isEmpty ? "{}" : payloadJson
        if payload.utf8.count > Self.maxCryptoPayloadBytes {
            return BrulionRpcResponse(
                status: .invalidArgument,
                json: "{\"ok\":false,\"error_code\":\"invalid_argument\",\"message\":\"HostEffect payload exceeds 4 MiB limit\"}"
            )
        }
        lock.lock()
        let runtime = self.rustRuntime
        lock.unlock()
        guard let runtime, runtime.isSessionOpen else {
            let escKind = BrulionFFIBridge.jsonEscape(trimmed)
            return BrulionRpcResponse(
                status: .rpcError,
                json: "{\"ok\":false,\"error_code\":\"delegate_rust_ffi\",\"message\":\"Audited Rust FFI backend is not attached for host effect \(escKind)\"}"
            )
        }
        return try runtime.hostEffect(effectKind: trimmed, payloadJson: payload)
    }

    public func hostEffect(effectKind: String, payloadJson: String = "{}") throws -> String {
        let resp = try hostEffectRaw(effectKind: effectKind, payloadJson: payloadJson)
        if resp.isRpcError {
            throw BrulionBridgeError.rpcError(rawJson: resp.json)
        }
        if resp.status != .ok {
            throw BrulionBridgeError.ffiStatus(resp.status)
        }
        return resp.json
    }

    public func hostEffectOutcome(effectKind: String, payloadJson: String = "{}") -> BrulionBoundaryOutcome {
        do {
            let resp = try hostEffectRaw(effectKind: effectKind, payloadJson: payloadJson)
            return BrulionBoundaryOutcome.classify(resp)
        } catch {
            return .failed(status: .internalError, rawJson: error.localizedDescription)
        }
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
