using System;
using System.Collections.Generic;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;

namespace Brulion.WinUI;

/// <summary>Backend route selected by <see cref="BrulionHybridRouter"/> for one RPC or host-effect call.</summary>
public enum BrulionHybridRoute
{
    Blood = 0,
    RustCrypto = 1,
    FailClosedRustFfi = 2,
    RustHostEffect = 3,
}

/// <summary>Paired routing decision and RPC response returned by <see cref="BrulionHybridRouter"/>.</summary>
public readonly record struct BrulionHybridRpcResult(BrulionHybridRoute Route, BrulionRpcResponse Response);

/// <summary>
/// Dynamic dual-backend router pairing Blood <c>brulion_blood</c> with audited Rust
/// <c>brulion_platform_ffi</c> (loaded via explicit path, <c>BRULION_RUST_FFI_LIB</c>, or
/// auto-discovered beside <see cref="AppContext.BaseDirectory"/>).
///
/// Security contract:
/// <list type="bullet">
///   <item>ALL 12 canonical <c>encryption.*</c> and <c>lock.*</c> RPCs — and any future method
///   in those namespaces — are routed strictly to audited Rust <c>brulion_session_rpc_call</c>
///   when loaded, freeing <c>BrulionBytes</c> unconditionally in <c>finally</c>.</item>
///   <item>Audited native <c>HostEffect</c> operations are routed through
///   <c>brulion_session_host_effect</c> when loaded, freeing <c>BrulionBytes</c>
///   unconditionally in <c>finally</c>.</item>
///   <item>When Rust FFI is unattached or fails ABI/export verification, crypto RPCs return
///   <c>delegate_rust_ffi</c> and host effects fail closed with their boundary code — never
///   silently falling back to stubs or Blood.</item>
///   <item>All marshaling uses pinned <see cref="GCHandle"/> slices and typed unmanaged
///   <c>Cdecl</c> delegates so <c>AllowUnsafeBlocks</c> is not required.</item>
/// </list>
/// </summary>
public sealed class BrulionHybridRouter : IDisposable
{
    public const string RustFfiEnvVar = "BRULION_RUST_FFI_LIB";
    public const uint ExpectedRustAbiVersion = 1u;
    private const int MaxResponseBytes = 32 * 1024 * 1024;

    public static string DefaultRustFfiFileName =>
        OperatingSystem.IsWindows() ? "brulion_platform_ffi.dll"
        : OperatingSystem.IsMacOS() ? "libbrulion_platform_ffi.dylib"
        : "libbrulion_platform_ffi.so";

    public static readonly IReadOnlyList<string> CanonicalCryptoMethods =
    [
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
    ];

    public static readonly IReadOnlyList<string> CanonicalHostEffectKinds =
    [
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
    ];

    /// <summary>Exact C11 layout of <c>struct BrulionBytes</c> from <c>contracts/brulion_ffi.h</c>.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct BrulionBytes
    {
        public nint Ptr;
        public nuint Len;
        public nuint Cap;
    }

    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    private delegate uint AbiVersionDelegate();

    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    private delegate void BytesFreeDelegate(BrulionBytes bytes);

    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    private delegate uint SessionNewMemoryDelegate(uint platform, out nint outSession);

    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    private delegate uint SessionNewDiskDelegate(
        nint configDirPtr,
        nuint configDirLen,
        nint dataDirPtr,
        nuint dataDirLen,
        uint platform,
        out nint outSession);

    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    private delegate void SessionFreeDelegate(nint session);

    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    private delegate uint SessionRpcCallDelegate(
        nint session,
        nint methodPtr,
        nuint methodLen,
        nint paramsPtr,
        nuint paramsLen,
        out BrulionBytes outResponseJson);

    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    private delegate uint SessionHostEffectDelegate(
        nint session,
        nint effectKindPtr,
        nuint effectKindLen,
        nint payloadPtr,
        nuint payloadLen,
        out BrulionBytes outResponseJson);

    private readonly object _gate = new();
    private nint _libHandle;
    private nint _sessionPtr;
    private BytesFreeDelegate? _bytesFree;
    private SessionFreeDelegate? _sessionFree;
    private SessionRpcCallDelegate? _sessionRpcCall;
    private SessionHostEffectDelegate? _sessionHostEffect;
    private bool _disposed;

    public bool IsRustFfiLoaded { get; private set; }
    public bool IsHostEffectAttached { get; private set; }
    public uint? RustAbiVersion { get; private set; }
    public string? LoadedLibraryPath { get; private set; }
    public string? RustLoadError { get; private set; }

    private BrulionHybridRouter(
        nint libHandle,
        nint sessionPtr,
        uint? abiVersion,
        string? loadedPath,
        string? loadError,
        BytesFreeDelegate? bytesFree,
        SessionFreeDelegate? sessionFree,
        SessionRpcCallDelegate? sessionRpcCall,
        SessionHostEffectDelegate? sessionHostEffect)
    {
        _libHandle = libHandle;
        _sessionPtr = sessionPtr;
        RustAbiVersion = abiVersion;
        LoadedLibraryPath = loadedPath;
        RustLoadError = loadError;
        _bytesFree = bytesFree;
        _sessionFree = sessionFree;
        _sessionRpcCall = sessionRpcCall;
        _sessionHostEffect = sessionHostEffect;
        IsRustFfiLoaded = libHandle != nint.Zero
            && sessionPtr != nint.Zero
            && bytesFree is not null
            && sessionFree is not null
            && sessionRpcCall is not null;
        IsHostEffectAttached = IsRustFfiLoaded && sessionHostEffect is not null;
    }

    ~BrulionHybridRouter() => DisposeInternal();

    /// <summary>
    /// Creates an unattached fail-closed router that never loads any native Rust library.
    /// Every crypto RPC returns <c>delegate_rust_ffi</c> and every host effect fails closed
    /// without calling Blood.
    /// </summary>
    public static BrulionHybridRouter CreateFailClosed(string? reason = null) =>
        new(nint.Zero, nint.Zero, null, null, reason, null, null, null, null);

    /// <summary>
    /// Attempts to load audited Rust <c>brulion_platform_ffi</c> from <paramref name="rustFfiLibPath"/>
    /// (or <c>BRULION_RUST_FFI_LIB</c> when null) and open an in-memory session.
    /// Falls back honestly to an unattached fail-closed router when unconfigured or load fails.
    /// </summary>
    public static BrulionHybridRouter TryOpenMemory(
        BrulionPlatform platform = BrulionPlatform.Windows,
        string? rustFfiLibPath = null)
    {
        string? targetPath = ResolveTargetPath(rustFfiLibPath);
        if (targetPath is null)
        {
            return CreateFailClosed();
        }
        return OpenWithSessionFactory(
            targetPath,
            (newMem, _) =>
            {
                uint st = newMem((uint)platform, out nint sess);
                return (st, sess);
            },
            useMemory: true);
    }

    /// <summary>
    /// Attempts to load audited Rust <c>brulion_platform_ffi</c> from <paramref name="rustFfiLibPath"/>
    /// (or <c>BRULION_RUST_FFI_LIB</c> when null) and open a filesystem-backed session using
    /// UTF-8 <c>(ptr, len)</c> slices (<c>(NULL, 0)</c> for omitted paths).
    /// Falls back honestly to an unattached fail-closed router when unconfigured or load fails.
    /// </summary>
    public static BrulionHybridRouter TryOpenDisk(
        string? configDir,
        string? dataDir,
        BrulionPlatform platform = BrulionPlatform.Windows,
        string? rustFfiLibPath = null)
    {
        string? targetPath = ResolveTargetPath(rustFfiLibPath);
        if (targetPath is null)
        {
            return CreateFailClosed();
        }
        return OpenWithSessionFactory(
            targetPath,
            (_, newDisk) => CallSessionNewDisk(newDisk, configDir, dataDir, platform),
            useMemory: false);
    }

    /// <summary>
    /// Returns <see langword="true"/> for all 12 canonical <c>encryption.*</c> and <c>lock.*</c>
    /// RPCs and any future method in those namespaces (whitespace-trimmed, case-insensitive).
    /// </summary>
    public static bool IsRustCryptoMethod(string? method)
    {
        if (string.IsNullOrWhiteSpace(method))
        {
            return false;
        }
        ReadOnlySpan<char> trimmed = method.AsSpan().Trim();
        return trimmed.StartsWith("encryption.", StringComparison.OrdinalIgnoreCase)
            || trimmed.StartsWith("lock.", StringComparison.OrdinalIgnoreCase);
    }

    /// <summary>
    /// Routes a crypto (<c>encryption.*</c> / <c>lock.*</c>) RPC strictly to audited Rust FFI,
    /// or returns fail-closed <c>delegate_rust_ffi</c> when Rust FFI is unattached.
    /// Never sends crypto RPCs to Blood.
    /// </summary>
    public BrulionRpcResponse RouteCryptoRpc(string method, string paramsJson = "{}")
    {
        if (!IsRustCryptoMethod(method))
        {
            throw new ArgumentException(
                $"Method '{method}' is not an encryption.* or lock.* crypto RPC.",
                nameof(method));
        }

        string trimmed = method.Trim();
        lock (_gate)
        {
            if (_disposed)
            {
                throw new ObjectDisposedException(nameof(BrulionHybridRouter));
            }
            if (!IsRustFfiLoaded)
            {
                return FailClosedResponse(trimmed, RustLoadError);
            }
            return InvokeRustSessionLocked(trimmed, paramsJson);
        }
    }

    /// <summary>
    /// Dispatches one RPC across Blood and audited Rust FFI. All <c>encryption.*</c> and
    /// <c>lock.*</c> RPCs are intercepted before <paramref name="bloodSession"/> is ever touched.
    /// </summary>
    public BrulionHybridRpcResult CallRpc(BrulionSession bloodSession, string method, string paramsJson = "{}")
    {
        ArgumentNullException.ThrowIfNull(bloodSession);

        if (IsRustCryptoMethod(method))
        {
            string trimmed = method.Trim();
            lock (_gate)
            {
                if (_disposed)
                {
                    throw new ObjectDisposedException(nameof(BrulionHybridRouter));
                }
                if (!IsRustFfiLoaded)
                {
                    return new BrulionHybridRpcResult(
                        BrulionHybridRoute.FailClosedRustFfi,
                        FailClosedResponse(trimmed, RustLoadError));
                }
                return new BrulionHybridRpcResult(
                    BrulionHybridRoute.RustCrypto,
                    InvokeRustSessionLocked(trimmed, paramsJson));
            }
        }

        return new BrulionHybridRpcResult(
            BrulionHybridRoute.Blood,
            bloodSession.RpcRaw(method, paramsJson));
    }

    /// <summary>
    /// Returns <see langword="true"/> when <paramref name="effectKind"/> matches one of the
    /// canonical host-effect boundaries documented in <c>contracts/brulion_ffi.h</c>.
    /// </summary>
    public static bool IsCanonicalHostEffectKind(string? effectKind)
    {
        if (string.IsNullOrWhiteSpace(effectKind))
        {
            return false;
        }
        string trimmed = effectKind.Trim();
        for (int i = 0; i < CanonicalHostEffectKinds.Count; i++)
        {
            if (string.Equals(CanonicalHostEffectKinds[i], trimmed, StringComparison.Ordinal))
            {
                return true;
            }
        }
        return false;
    }

    /// <summary>
    /// Executes one audited native <c>HostEffect</c> via <c>brulion_session_host_effect</c>,
    /// or fails closed honestly when Rust FFI (or the host-effect export) is unattached.
    /// </summary>
    public BrulionRpcResponse ExecuteHostEffect(string effectKind, string payloadJson = "{}") =>
        CallHostEffect(effectKind, payloadJson).Response;

    /// <summary>
    /// Dispatches one native <c>HostEffect</c> and returns both the selected route and response.
    /// Never silently falls back to stubs or Blood when Rust FFI is unattached.
    /// </summary>
    public BrulionHybridRpcResult CallHostEffect(string effectKind, string payloadJson = "{}")
    {
        if (string.IsNullOrWhiteSpace(effectKind))
        {
            throw new ArgumentException("Host effect kind must be non-empty.", nameof(effectKind));
        }

        string trimmed = effectKind.Trim();
        lock (_gate)
        {
            if (_disposed)
            {
                throw new ObjectDisposedException(nameof(BrulionHybridRouter));
            }
            if (!IsRustFfiLoaded)
            {
                return new BrulionHybridRpcResult(
                    BrulionHybridRoute.FailClosedRustFfi,
                    FailClosedHostEffectResponse(trimmed, RustLoadError));
            }
            if (_sessionHostEffect is null)
            {
                return new BrulionHybridRpcResult(
                    BrulionHybridRoute.FailClosedRustFfi,
                    FailClosedHostEffectResponse(
                        trimmed,
                        "loaded brulion_platform_ffi is missing brulion_session_host_effect export"));
            }
            return new BrulionHybridRpcResult(
                BrulionHybridRoute.RustHostEffect,
                InvokeRustHostEffectLocked(trimmed, payloadJson));
        }
    }

    /// <summary>
    /// Internal test hook to dispatch any RPC directly on the attached Rust FFI session
    /// (for example, opening a Rust vault before running a live E2EE round-trip test).
    /// Fails closed when unattached.
    /// </summary>
    internal BrulionRpcResponse CallRustSessionRaw(string method, string paramsJson = "{}")
    {
        if (string.IsNullOrWhiteSpace(method))
        {
            throw new ArgumentException("RPC method must be non-empty.", nameof(method));
        }

        string trimmed = method.Trim();
        lock (_gate)
        {
            if (_disposed)
            {
                throw new ObjectDisposedException(nameof(BrulionHybridRouter));
            }
            if (!IsRustFfiLoaded)
            {
                return FailClosedResponse(trimmed, RustLoadError);
            }
            return InvokeRustSessionLocked(trimmed, paramsJson);
        }
    }

    public void Dispose()
    {
        DisposeInternal();
        GC.SuppressFinalize(this);
    }

    private void DisposeInternal()
    {
        lock (_gate)
        {
            if (_disposed)
            {
                return;
            }
            _disposed = true;
            IsRustFfiLoaded = false;
            IsHostEffectAttached = false;

            nint sess = _sessionPtr;
            _sessionPtr = nint.Zero;
            SessionFreeDelegate? freeFn = _sessionFree;
            if (sess != nint.Zero && freeFn is not null)
            {
                freeFn(sess);
            }

            _bytesFree = null;
            _sessionFree = null;
            _sessionRpcCall = null;
            _sessionHostEffect = null;
            LoadedLibraryPath = null;
            RustAbiVersion = null;

            nint lib = _libHandle;
            _libHandle = nint.Zero;
            if (lib != nint.Zero)
            {
                NativeLibrary.Free(lib);
            }
        }
    }

    private BrulionRpcResponse InvokeRustSessionLocked(string method, string paramsJson)
    {
        BytesFreeDelegate bytesFree = _bytesFree!;
        SessionRpcCallDelegate rpcCall = _sessionRpcCall!;

        byte[] methodBytes = Encoding.UTF8.GetBytes(method);
        byte[] paramsBytes = Encoding.UTF8.GetBytes(string.IsNullOrEmpty(paramsJson) ? "{}" : paramsJson);

        GCHandle methodHandle = GCHandle.Alloc(methodBytes, GCHandleType.Pinned);
        GCHandle paramsHandle = GCHandle.Alloc(paramsBytes, GCHandleType.Pinned);
        BrulionBytes outBytes = default;
        try
        {
            uint rawStatus = rpcCall(
                _sessionPtr,
                methodHandle.AddrOfPinnedObject(),
                (nuint)methodBytes.Length,
                paramsHandle.AddrOfPinnedObject(),
                (nuint)paramsBytes.Length,
                out outBytes);

            BrulionStatus status = MapRustStatus(rawStatus);
            string payload = ReadBrulionBytes(outBytes);
            return new BrulionRpcResponse(status, payload);
        }
        finally
        {
            bytesFree(outBytes);
            if (paramsHandle.IsAllocated)
            {
                paramsHandle.Free();
            }
            if (methodHandle.IsAllocated)
            {
                methodHandle.Free();
            }
        }
    }

    private BrulionRpcResponse InvokeRustHostEffectLocked(string effectKind, string payloadJson)
    {
        BytesFreeDelegate bytesFree = _bytesFree!;
        SessionHostEffectDelegate hostEffect = _sessionHostEffect!;

        byte[] kindBytes = Encoding.UTF8.GetBytes(effectKind);
        byte[] payloadBytes = Encoding.UTF8.GetBytes(string.IsNullOrEmpty(payloadJson) ? "{}" : payloadJson);

        GCHandle kindHandle = GCHandle.Alloc(kindBytes, GCHandleType.Pinned);
        GCHandle payloadHandle = GCHandle.Alloc(payloadBytes, GCHandleType.Pinned);
        BrulionBytes outBytes = default;
        try
        {
            uint rawStatus = hostEffect(
                _sessionPtr,
                kindHandle.AddrOfPinnedObject(),
                (nuint)kindBytes.Length,
                payloadHandle.AddrOfPinnedObject(),
                (nuint)payloadBytes.Length,
                out outBytes);

            BrulionStatus status = MapRustStatus(rawStatus);
            string payload = ReadBrulionBytes(outBytes);
            return new BrulionRpcResponse(status, payload);
        }
        finally
        {
            bytesFree(outBytes);
            if (payloadHandle.IsAllocated)
            {
                payloadHandle.Free();
            }
            if (kindHandle.IsAllocated)
            {
                kindHandle.Free();
            }
        }
    }

    private static string ReadBrulionBytes(BrulionBytes bytes)
    {
        if (bytes.Ptr == nint.Zero || bytes.Len == 0)
        {
            return string.Empty;
        }
        if (bytes.Len > (nuint)MaxResponseBytes)
        {
            throw new BrulionFfiException(
                BrulionStatus.InternalError,
                $"Rust FFI response length {bytes.Len} exceeds {MaxResponseBytes} byte limit.");
        }
        int len = checked((int)bytes.Len);
        byte[] copy = new byte[len];
        Marshal.Copy(bytes.Ptr, copy, 0, len);
        return Encoding.UTF8.GetString(copy);
    }

    private static BrulionStatus MapRustStatus(uint rawStatus) => rawStatus switch
    {
        (uint)BrulionStatus.Ok => BrulionStatus.Ok,
        (uint)BrulionStatus.InvalidArgument => BrulionStatus.InvalidArgument,
        (uint)BrulionStatus.InvalidUtf8 => BrulionStatus.InvalidUtf8,
        (uint)BrulionStatus.RpcError => BrulionStatus.RpcError,
        (uint)BrulionStatus.InternalError => BrulionStatus.InternalError,
        (uint)BrulionStatus.Panic => BrulionStatus.Panic,
        _ => BrulionStatus.InternalError,
    };

    /// <summary>
    /// Resolves the audited Rust FFI library path using explicit override,
    /// <c>BRULION_RUST_FFI_LIB</c>, or auto-discovery beside <see cref="AppContext.BaseDirectory"/>.
    /// </summary>
    public static string? ResolveLibraryPath(string? explicitPath = null) =>
        ResolveLibraryPath(
            explicitPath,
            Environment.GetEnvironmentVariable(RustFfiEnvVar),
            AppContext.BaseDirectory);

    internal static string? ResolveLibraryPath(
        string? explicitPath,
        string? envPath,
        string? baseDirectory)
    {
        if (!string.IsNullOrWhiteSpace(explicitPath))
        {
            return explicitPath.Trim();
        }
        if (!string.IsNullOrWhiteSpace(envPath))
        {
            return envPath.Trim();
        }
        if (!string.IsNullOrWhiteSpace(baseDirectory))
        {
            string candidate = Path.Combine(baseDirectory, DefaultRustFfiFileName);
            if (File.Exists(candidate))
            {
                return candidate;
            }
        }
        return null;
    }

    private static string? ResolveTargetPath(string? explicitPath) =>
        ResolveLibraryPath(explicitPath);

    private static (uint Status, nint Session) CallSessionNewDisk(
        SessionNewDiskDelegate newDisk,
        string? configDir,
        string? dataDir,
        BrulionPlatform platform)
    {
        bool hasCfg = !string.IsNullOrEmpty(configDir);
        bool hasData = !string.IsNullOrEmpty(dataDir);
        byte[]? cfgBytes = hasCfg ? Encoding.UTF8.GetBytes(configDir!) : null;
        byte[]? dataBytes = hasData ? Encoding.UTF8.GetBytes(dataDir!) : null;
        GCHandle cfgHandle = cfgBytes is not null ? GCHandle.Alloc(cfgBytes, GCHandleType.Pinned) : default;
        GCHandle dataHandle = dataBytes is not null ? GCHandle.Alloc(dataBytes, GCHandleType.Pinned) : default;
        try
        {
            nint cfgPtr = cfgHandle.IsAllocated ? cfgHandle.AddrOfPinnedObject() : nint.Zero;
            nuint cfgLen = cfgBytes is not null ? (nuint)cfgBytes.Length : 0;
            nint dataPtr = dataHandle.IsAllocated ? dataHandle.AddrOfPinnedObject() : nint.Zero;
            nuint dataLen = dataBytes is not null ? (nuint)dataBytes.Length : 0;
            uint st = newDisk(cfgPtr, cfgLen, dataPtr, dataLen, (uint)platform, out nint sess);
            return (st, sess);
        }
        finally
        {
            if (dataHandle.IsAllocated)
            {
                dataHandle.Free();
            }
            if (cfgHandle.IsAllocated)
            {
                cfgHandle.Free();
            }
        }
    }

    private static BrulionHybridRouter OpenWithSessionFactory(
        string libraryPath,
        Func<SessionNewMemoryDelegate, SessionNewDiskDelegate, (uint Status, nint Session)> createSession,
        bool useMemory)
    {
        if (!NativeLibrary.TryLoad(libraryPath, out nint libHandle))
        {
            return CreateFailClosed($"Failed to load '{libraryPath}'.");
        }

        if (!TryBindExport(libHandle, "brulion_ffi_abi_version", out AbiVersionDelegate? abiVersionFn)
            || !TryBindExport(libHandle, "brulion_bytes_free", out BytesFreeDelegate? bytesFreeFn)
            || !TryBindExport(libHandle, "brulion_session_new_memory", out SessionNewMemoryDelegate? newMemFn)
            || !TryBindExport(libHandle, "brulion_session_new", out SessionNewDiskDelegate? newDiskFn)
            || !TryBindExport(libHandle, "brulion_session_free", out SessionFreeDelegate? sessionFreeFn)
            || !TryBindExport(libHandle, "brulion_session_rpc_call", out SessionRpcCallDelegate? rpcCallFn))
        {
            NativeLibrary.Free(libHandle);
            return CreateFailClosed($"Library '{libraryPath}' is missing one or more required brulion_platform_ffi exports.");
        }

        _ = TryBindExport(libHandle, "brulion_session_host_effect", out SessionHostEffectDelegate? hostEffectFn);

        uint abi = abiVersionFn!();
        if (abi != ExpectedRustAbiVersion)
        {
            NativeLibrary.Free(libHandle);
            return CreateFailClosed($"Rust FFI ABI mismatch: expected {ExpectedRustAbiVersion}, got {abi}.");
        }

        (uint status, nint sessionPtr) = createSession(newMemFn!, newDiskFn!);
        if (status != (uint)BrulionStatus.Ok || sessionPtr == nint.Zero)
        {
            if (sessionPtr != nint.Zero)
            {
                sessionFreeFn!(sessionPtr);
            }
            NativeLibrary.Free(libHandle);
            string ctorName = useMemory ? "brulion_session_new_memory" : "brulion_session_new";
            return CreateFailClosed($"{ctorName} failed with status {MapRustStatus(status)}.");
        }

        return new BrulionHybridRouter(
            libHandle,
            sessionPtr,
            abi,
            libraryPath,
            null,
            bytesFreeFn,
            sessionFreeFn,
            rpcCallFn,
            hostEffectFn);
    }

    private static bool TryBindExport<TDelegate>(nint libHandle, string exportName, out TDelegate? fn)
        where TDelegate : Delegate
    {
        if (!NativeLibrary.TryGetExport(libHandle, exportName, out nint symbol) || symbol == nint.Zero)
        {
            fn = null;
            return false;
        }
        fn = Marshal.GetDelegateForFunctionPointer<TDelegate>(symbol);
        return true;
    }

    private static BrulionRpcResponse FailClosedResponse(string method, string? loadError)
    {
        string trimmed = string.IsNullOrWhiteSpace(method) ? "<empty>" : method.Trim();
        string detail = string.IsNullOrWhiteSpace(loadError)
            ? $"RPC '{trimmed}' requires audited Rust brulion_platform_ffi (set {RustFfiEnvVar} or place {DefaultRustFfiFileName} beside the executable)."
            : $"RPC '{trimmed}' requires audited Rust brulion_platform_ffi ({loadError}).";
        string json =
            $"{{\"code\":\"delegate_rust_ffi\",\"error_code\":\"delegate_rust_ffi\",\"message\":\"{BrulionViewModel.EscapeJson(detail)}\"}}";
        return new BrulionRpcResponse(BrulionStatus.RpcError, json);
    }

    internal static BrulionRpcResponse FailClosedHostEffectResponse(string effectKind, string? loadError)
    {
        string trimmed = string.IsNullOrWhiteSpace(effectKind) ? "<empty>" : effectKind.Trim();
        string detail = string.IsNullOrWhiteSpace(loadError)
            ? $"Host effect '{trimmed}' requires audited Rust brulion_platform_ffi (set {RustFfiEnvVar} or place {DefaultRustFfiFileName} beside the executable)."
            : $"Host effect '{trimmed}' requires audited Rust brulion_platform_ffi ({loadError}).";
        string code = BrulionViewModel.EscapeJson(trimmed);
        string json =
            $"{{\"code\":\"{code}\",\"error_code\":\"{code}\",\"message\":\"{BrulionViewModel.EscapeJson(detail)}\"}}";
        return new BrulionRpcResponse(BrulionStatus.RpcError, json);
    }
}
