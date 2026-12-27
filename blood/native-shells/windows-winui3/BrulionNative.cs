using System;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;
using System.Threading;

namespace Brulion.WinUI;

/// <summary>Fixed-width status codes matching Blood <c>brulion_cabi</c> and <c>contracts/brulion_ffi.h</c>.</summary>
public enum BrulionStatus : uint
{
    Ok = 0,
    InvalidArgument = 1,
    InvalidUtf8 = 2,
    RpcError = 3,
    InternalError = 4,
    Panic = 5,
    BufferTooSmall = 6,
    Busy = 7,
    UnsupportedPlatform = 8,
}

/// <summary>Fixed-width platform identifiers matching <c>contracts/brulion_ffi.h</c>.</summary>
public enum BrulionPlatform : uint
{
    Linux = 0,
    MacOS = 1,
    Windows = 2,
    Android = 3,
    IOS = 4,
    Web = 5,
}

/// <summary>Structured JSON-RPC, host command, or UI action response returned by <see cref="BrulionSession"/>.</summary>
public readonly record struct BrulionRpcResponse(BrulionStatus Status, string Json)
{
    public bool IsOk => Status == BrulionStatus.Ok;
    public bool IsRpcError => Status == BrulionStatus.RpcError;

    public bool IsDelegatedToRustFfi =>
        Status == BrulionStatus.RpcError
        && string.Equals(ExtractErrorCode(), "delegate_rust_ffi", StringComparison.Ordinal);

    public bool RequiresHostTls =>
        Status == BrulionStatus.RpcError
        && (string.Equals(ExtractErrorCode(), "host_tls_required", StringComparison.Ordinal)
            || string.Equals(ExtractRoute(), "HostTlsRequired", StringComparison.Ordinal));

    public bool RequiresHostRuntime
    {
        get
        {
            if (Status != BrulionStatus.RpcError)
            {
                return false;
            }
            string? code = ExtractErrorCode();
            string? route = ExtractRoute();
            return string.Equals(route, "HostRuntimeRequired", StringComparison.Ordinal)
                || string.Equals(code, "host_runtime_required", StringComparison.Ordinal)
                || string.Equals(code, "host_process_runtime_required", StringComparison.Ordinal)
                || string.Equals(code, "host_llm_provider_required", StringComparison.Ordinal)
                || string.Equals(code, "host_sandbox_vm_required", StringComparison.Ordinal)
                || string.Equals(code, "host_pty_required", StringComparison.Ordinal)
                || string.Equals(code, "host_pdf_codec_required", StringComparison.Ordinal)
                || string.Equals(code, "host_image_codec_required", StringComparison.Ordinal)
                || string.Equals(code, "host_stt_runtime_required", StringComparison.Ordinal);
        }
    }

    public bool RequiresPlatformAdapter =>
        Status == BrulionStatus.RpcError
        && (string.Equals(ExtractErrorCode(), "host_os_adapter_required", StringComparison.Ordinal)
            || string.Equals(ExtractRoute(), "PlatformAdapter", StringComparison.Ordinal));

    public bool IsFailClosedBoundary =>
        IsDelegatedToRustFfi || RequiresHostTls || RequiresHostRuntime || RequiresPlatformAdapter;

    public string? ExtractErrorCode() => ExtractStringField("error_code") ?? ExtractStringField("code");

    public string? ExtractErrorMessage() => ExtractStringField("error_message") ?? ExtractStringField("message");

    public string? ExtractRoute() => ExtractStringField("route");

    public string? ExtractResultJson() => ExtractStringField("result_json");

    private string? ExtractStringField(string fieldName)
    {
        if (string.IsNullOrWhiteSpace(Json))
        {
            return null;
        }
        try
        {
            using JsonDocument doc = JsonDocument.Parse(Json);
            if (doc.RootElement.ValueKind != JsonValueKind.Object)
            {
                return null;
            }
            if (doc.RootElement.TryGetProperty(fieldName, out JsonElement prop)
                && prop.ValueKind == JsonValueKind.String)
            {
                return prop.GetString();
            }
            if (doc.RootElement.TryGetProperty("error", out JsonElement errObj)
                && errObj.ValueKind == JsonValueKind.Object
                && errObj.TryGetProperty(fieldName, out JsonElement nested)
                && nested.ValueKind == JsonValueKind.String)
            {
                return nested.GetString();
            }
        }
        catch (JsonException)
        {
            return null;
        }
        return null;
    }
}

public sealed class BrulionFfiException : Exception
{
    public BrulionStatus Status { get; }
    public string RawJson { get; }

    public BrulionFfiException(BrulionStatus status, string message, string rawJson = "")
        : base(message)
    {
        Status = status;
        RawJson = rawJson;
    }
}

/// <summary>
/// Cross-platform P/Invoke client for <c>brulion_blood</c> (<c>brulion_blood.dll</c> on Windows,
/// <c>libbrulion_blood.so</c> on Linux, <c>libbrulion_blood.dylib</c> on macOS).
/// </summary>
public static class BrulionNative
{
    public const string LibraryName = "brulion_blood";
    private const int InitialRpcBufferBytes = 65_536;
    private const int MaxBufferBytes = 32 * 1024 * 1024;
    private const int MaxTwoPhaseAttempts = 4;

    static BrulionNative()
    {
        NativeLibrary.SetDllImportResolver(typeof(BrulionNative).Assembly, ResolveLibrary);
    }

    private static nint ResolveLibrary(string libraryName, Assembly assembly, DllImportSearchPath? searchPath)
    {
        if (!string.Equals(libraryName, LibraryName, StringComparison.Ordinal))
        {
            return nint.Zero;
        }
        string? explicitPath = Environment.GetEnvironmentVariable("BRULION_BLOOD_LIB");
        if (!string.IsNullOrWhiteSpace(explicitPath) && NativeLibrary.TryLoad(explicitPath, out nint direct))
        {
            return direct;
        }
        return NativeLibrary.TryLoad(libraryName, assembly, searchPath, out nint resolved)
            ? resolved
            : nint.Zero;
    }

    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint brulion_blood_abi_version();

    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint brulion_blood_version(
        [Out] byte[] outPtr,
        nuint outLen,
        out ulong needed);

    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint brulion_blood_design_tokens_json(
        [Out] byte[] outPtr,
        nuint outLen,
        out ulong needed);

    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint brulion_blood_session_new_memory(
        uint platform,
        out ulong outHandle);

    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint brulion_blood_session_new_disk(
        [In] byte[] cfgPtr,
        nuint cfgLen,
        [In] byte[] dataPtr,
        nuint dataLen,
        uint platform,
        out ulong outHandle);

    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint brulion_blood_session_free(ulong handle);

    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint brulion_blood_session_rpc_call(
        ulong handle,
        [In] byte[] methodPtr,
        nuint methodLen,
        [In] byte[] paramsPtr,
        nuint paramsLen,
        [Out] byte[] outPtr,
        nuint outLen,
        out ulong needed);

    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint brulion_blood_session_poll_events(
        ulong handle,
        [Out] byte[] outPtr,
        nuint outLen,
        out ulong needed);

    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint brulion_blood_session_persistence_rev(
        ulong handle,
        out ulong outRev);

    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint brulion_blood_session_host_call(
        ulong handle,
        [In] byte[] commandPtr,
        nuint commandLen,
        [In] byte[] paramsPtr,
        nuint paramsLen,
        [Out] byte[] outPtr,
        nuint outLen,
        out ulong needed);

    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint brulion_blood_session_ui_action(
        ulong handle,
        [In] byte[] actionPtr,
        nuint actionLen,
        [Out] byte[] outPtr,
        nuint outLen,
        out ulong needed);

    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint brulion_blood_session_ui_state(
        ulong handle,
        [Out] byte[] outPtr,
        nuint outLen,
        out ulong needed);

    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint brulion_blood_i18n_translate(
        [In] byte[] localePtr,
        nuint localeLen,
        [In] byte[] keyPtr,
        nuint keyLen,
        ulong count,
        uint hasCount,
        [Out] byte[] outPtr,
        nuint outLen,
        out ulong needed);

    private delegate uint QueryBytesFn(byte[] outPtr, nuint outLen, out ulong needed);

    public static uint AbiVersion() => brulion_blood_abi_version();

    public static string Version() => QueryTwoPhaseString(brulion_blood_version);

    public static string DesignTokensJson() => QueryTwoPhaseString(brulion_blood_design_tokens_json);

    public static string I18nTranslate(string locale, string key, ulong? count = null)
    {
        byte[] locBytes = Encoding.UTF8.GetBytes(string.IsNullOrEmpty(locale) ? "en" : locale);
        byte[] keyBytes = Encoding.UTF8.GetBytes(key ?? string.Empty);
        ulong countVal = count ?? 0UL;
        uint hasCount = count.HasValue ? 1u : 0u;
        return QueryTwoPhaseString((byte[] buf, nuint len, out ulong needed) =>
            brulion_blood_i18n_translate(
                locBytes, (nuint)locBytes.Length,
                keyBytes, (nuint)keyBytes.Length,
                countVal, hasCount,
                buf, len, out needed));
    }

    internal static ulong OpenMemoryHandle(BrulionPlatform platform)
    {
        var st = (BrulionStatus)brulion_blood_session_new_memory((uint)platform, out ulong handle);
        if (st != BrulionStatus.Ok || handle == 0)
        {
            throw new BrulionFfiException(st, $"brulion_blood_session_new_memory failed: {st}");
        }
        return handle;
    }

    internal static ulong OpenDiskHandle(string configDir, string dataDir, BrulionPlatform platform)
    {
        byte[] cfg = string.IsNullOrEmpty(configDir) ? new byte[1] : Encoding.UTF8.GetBytes(configDir);
        nuint cfgLen = string.IsNullOrEmpty(configDir) ? 0 : (nuint)cfg.Length;
        byte[] data = string.IsNullOrEmpty(dataDir) ? new byte[1] : Encoding.UTF8.GetBytes(dataDir);
        nuint dataLen = string.IsNullOrEmpty(dataDir) ? 0 : (nuint)data.Length;

        var st = (BrulionStatus)brulion_blood_session_new_disk(
            cfg,
            cfgLen,
            data,
            dataLen,
            (uint)platform,
            out ulong handle);
        if (st != BrulionStatus.Ok || handle == 0)
        {
            throw new BrulionFfiException(st, $"brulion_blood_session_new_disk failed: {st}");
        }
        return handle;
    }

    internal static BrulionStatus FreeHandle(ulong handle) =>
        (BrulionStatus)brulion_blood_session_free(handle);

    internal static BrulionRpcResponse CallRpc(ulong handle, string method, string paramsJson)
    {
        if (string.IsNullOrWhiteSpace(method))
        {
            throw new ArgumentException("RPC method must be non-empty.", nameof(method));
        }
        byte[] methodBytes = Encoding.UTF8.GetBytes(method);
        byte[] paramsBytes = Encoding.UTF8.GetBytes(string.IsNullOrEmpty(paramsJson) ? "{}" : paramsJson);

        int capacity = InitialRpcBufferBytes;
        for (int attempt = 0; attempt < MaxTwoPhaseAttempts; attempt++)
        {
            byte[] buffer = new byte[capacity];
            var st = (BrulionStatus)brulion_blood_session_rpc_call(
                handle,
                methodBytes,
                (nuint)methodBytes.Length,
                paramsBytes,
                (nuint)paramsBytes.Length,
                buffer,
                (nuint)buffer.Length,
                out ulong needed);

            if (st == BrulionStatus.BufferTooSmall)
            {
                if (needed == 0 || needed > (ulong)MaxBufferBytes)
                {
                    throw new BrulionFfiException(BrulionStatus.InternalError, "Invalid RPC buffer size request.");
                }
                capacity = (int)needed;
                continue;
            }

            if (st == BrulionStatus.Ok || st == BrulionStatus.RpcError)
            {
                int actual = (int)Math.Min(needed, (ulong)buffer.Length);
                string text = Encoding.UTF8.GetString(buffer, 0, actual);
                return new BrulionRpcResponse(st, text);
            }

            throw new BrulionFfiException(st, $"brulion_blood_session_rpc_call('{method}') failed: {st}");
        }

        throw new BrulionFfiException(
            BrulionStatus.InternalError,
            $"brulion_blood_session_rpc_call('{method}') exceeded two-phase retry limit.");
    }

    internal static BrulionRpcResponse CallHost(ulong handle, string command, string paramsJson)
    {
        if (string.IsNullOrWhiteSpace(command))
        {
            throw new ArgumentException("Host command must be non-empty.", nameof(command));
        }
        byte[] cmdBytes = Encoding.UTF8.GetBytes(command);
        byte[] paramsBytes = Encoding.UTF8.GetBytes(string.IsNullOrEmpty(paramsJson) ? "{}" : paramsJson);

        int capacity = InitialRpcBufferBytes;
        for (int attempt = 0; attempt < MaxTwoPhaseAttempts; attempt++)
        {
            byte[] buffer = new byte[capacity];
            var st = (BrulionStatus)brulion_blood_session_host_call(
                handle,
                cmdBytes,
                (nuint)cmdBytes.Length,
                paramsBytes,
                (nuint)paramsBytes.Length,
                buffer,
                (nuint)buffer.Length,
                out ulong needed);

            if (st == BrulionStatus.BufferTooSmall)
            {
                if (needed == 0 || needed > (ulong)MaxBufferBytes)
                {
                    throw new BrulionFfiException(BrulionStatus.InternalError, "Invalid host buffer size request.");
                }
                capacity = (int)needed;
                continue;
            }

            if (st == BrulionStatus.Ok || st == BrulionStatus.RpcError)
            {
                int actual = (int)Math.Min(needed, (ulong)buffer.Length);
                string text = Encoding.UTF8.GetString(buffer, 0, actual);
                return new BrulionRpcResponse(st, text);
            }

            throw new BrulionFfiException(st, $"brulion_blood_session_host_call('{command}') failed: {st}");
        }

        throw new BrulionFfiException(
            BrulionStatus.InternalError,
            $"brulion_blood_session_host_call('{command}') exceeded two-phase retry limit.");
    }

    internal static BrulionRpcResponse CallUiAction(ulong handle, string actionJson)
    {
        if (string.IsNullOrWhiteSpace(actionJson))
        {
            throw new ArgumentException("UI action JSON must be non-empty.", nameof(actionJson));
        }
        byte[] actBytes = Encoding.UTF8.GetBytes(actionJson);

        int capacity = InitialRpcBufferBytes;
        for (int attempt = 0; attempt < MaxTwoPhaseAttempts; attempt++)
        {
            byte[] buffer = new byte[capacity];
            var st = (BrulionStatus)brulion_blood_session_ui_action(
                handle,
                actBytes,
                (nuint)actBytes.Length,
                buffer,
                (nuint)buffer.Length,
                out ulong needed);

            if (st == BrulionStatus.BufferTooSmall)
            {
                if (needed == 0 || needed > (ulong)MaxBufferBytes)
                {
                    throw new BrulionFfiException(BrulionStatus.InternalError, "Invalid ui_action buffer size request.");
                }
                capacity = (int)needed;
                continue;
            }

            if (st == BrulionStatus.Ok || st == BrulionStatus.RpcError)
            {
                int actual = (int)Math.Min(needed, (ulong)buffer.Length);
                string text = Encoding.UTF8.GetString(buffer, 0, actual);
                return new BrulionRpcResponse(st, text);
            }

            throw new BrulionFfiException(st, $"brulion_blood_session_ui_action failed: {st}");
        }

        throw new BrulionFfiException(
            BrulionStatus.InternalError,
            "brulion_blood_session_ui_action exceeded two-phase retry limit.");
    }

    internal static string GetUiState(ulong handle) =>
        QueryTwoPhaseString((byte[] buf, nuint len, out ulong needed) =>
            brulion_blood_session_ui_state(handle, buf, len, out needed));

    internal static string PollEvents(ulong handle)
    {
        byte[] dummy = new byte[1];
        var st = (BrulionStatus)brulion_blood_session_poll_events(handle, dummy, 0, out ulong needed);
        if (st == BrulionStatus.Ok && needed == 0)
        {
            return "[]";
        }
        if (st != BrulionStatus.BufferTooSmall && st != BrulionStatus.Ok)
        {
            throw new BrulionFfiException(st, $"brulion_blood_session_poll_events probe failed: {st}");
        }
        if (needed > (ulong)MaxBufferBytes)
        {
            throw new BrulionFfiException(BrulionStatus.InternalError, "Event payload exceeds 32 MiB limit.");
        }

        byte[] buffer = new byte[Math.Max((int)needed, 1)];
        st = (BrulionStatus)brulion_blood_session_poll_events(handle, buffer, (nuint)needed, out ulong needed2);
        if (st != BrulionStatus.Ok)
        {
            throw new BrulionFfiException(st, $"brulion_blood_session_poll_events read failed: {st}");
        }
        int actual = (int)Math.Min(needed2, (ulong)buffer.Length);
        return Encoding.UTF8.GetString(buffer, 0, actual);
    }

    internal static ulong PersistenceRev(ulong handle)
    {
        var st = (BrulionStatus)brulion_blood_session_persistence_rev(handle, out ulong rev);
        if (st != BrulionStatus.Ok)
        {
            throw new BrulionFfiException(st, $"brulion_blood_session_persistence_rev failed: {st}");
        }
        return rev;
    }

    private static string QueryTwoPhaseString(QueryBytesFn fn)
    {
        byte[] dummy = new byte[1];
        var st = (BrulionStatus)fn(dummy, 0, out ulong needed);
        if (st != BrulionStatus.Ok && st != BrulionStatus.BufferTooSmall)
        {
            throw new BrulionFfiException(st, $"Two-phase query probe failed: {st}");
        }
        if (needed == 0)
        {
            return string.Empty;
        }
        if (needed > (ulong)MaxBufferBytes)
        {
            throw new BrulionFfiException(BrulionStatus.InternalError, "Two-phase payload exceeds limit.");
        }

        byte[] buffer = new byte[(int)needed];
        st = (BrulionStatus)fn(buffer, (nuint)buffer.Length, out ulong needed2);
        if (st != BrulionStatus.Ok)
        {
            throw new BrulionFfiException(st, $"Two-phase query read failed: {st}");
        }
        int actual = (int)Math.Min(needed2, (ulong)buffer.Length);
        return Encoding.UTF8.GetString(buffer, 0, actual);
    }
}

/// <summary>Managed RAII wrapper owning one <c>libbrulion_blood</c> session handle.</summary>
public sealed class BrulionSession : IDisposable
{
    private long _handle;
    public BrulionPlatform Platform { get; }

    private BrulionSession(ulong handle, BrulionPlatform platform)
    {
        _handle = unchecked((long)handle);
        Platform = platform;
    }

    ~BrulionSession() => DisposeInternal();

    public static BrulionSession OpenMemory(BrulionPlatform platform = BrulionPlatform.Windows) =>
        new(BrulionNative.OpenMemoryHandle(platform), platform);

    public static BrulionSession OpenDisk(
        string configDir,
        string dataDir,
        BrulionPlatform platform = BrulionPlatform.Windows) =>
        new(BrulionNative.OpenDiskHandle(configDir, dataDir, platform), platform);

    private ulong RequireHandle()
    {
        long h = Volatile.Read(ref _handle);
        if (h == 0)
        {
            throw new ObjectDisposedException(nameof(BrulionSession));
        }
        return unchecked((ulong)h);
    }

    public BrulionRpcResponse RpcRaw(string method, string paramsJson = "{}") =>
        BrulionNative.CallRpc(RequireHandle(), method, paramsJson);

    public string Rpc(string method, string paramsJson = "{}")
    {
        BrulionRpcResponse resp = RpcRaw(method, paramsJson);
        if (!resp.IsOk)
        {
            throw new BrulionFfiException(resp.Status, $"RPC '{method}' failed: {resp.Json}", resp.Json);
        }
        return resp.Json;
    }

    public BrulionRpcResponse HostCallRaw(string command, string paramsJson = "{}") =>
        BrulionNative.CallHost(RequireHandle(), command, paramsJson);

    public BrulionRpcResponse UiActionRaw(string actionJson) =>
        BrulionNative.CallUiAction(RequireHandle(), actionJson);

    public string UiState() => BrulionNative.GetUiState(RequireHandle());

    public string PollEvents() => BrulionNative.PollEvents(RequireHandle());

    public ulong PersistenceRev() => BrulionNative.PersistenceRev(RequireHandle());

    public bool VerifyRustCryptoTcb()
    {
        BrulionRpcResponse enc = RpcRaw("encryption.status", "{}");
        BrulionRpcResponse lck = RpcRaw("lock.status", "{}");
        return enc.IsDelegatedToRustFfi && lck.IsDelegatedToRustFfi;
    }

    public void Dispose()
    {
        DisposeInternal();
        GC.SuppressFinalize(this);
    }

    private void DisposeInternal()
    {
        long h = Interlocked.Exchange(ref _handle, 0);
        if (h != 0)
        {
            _ = BrulionNative.FreeHandle(unchecked((ulong)h));
        }
    }
}
