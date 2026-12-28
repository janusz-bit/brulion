using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Linq;
using System.Runtime.CompilerServices;
using System.Text;

namespace Brulion.WinUI;

/// <summary>Normative Nocny 2 &amp; Papier 2 palette hexes from <c>contracts/design-tokens.v1.json</c>.</summary>
public static class BrulionThemeTokens
{
    public const string Nocny2Bg = "#000000";
    public const string Nocny2BgRail = "#08080a";
    public const string Nocny2BgPane = "#0e0e11";
    public const string Nocny2Fg = "#ededf0";
    public const string Nocny2Accent = "#ff7a66";

    public const string Papier2Bg = "#fbfcfd";
    public const string Papier2BgRail = "#e9ecf0";
    public const string Papier2BgPane = "#f0f2f5";
    public const string Papier2Fg = "#1f2430";
    public const string Papier2Accent = "#b8461c";

    public static readonly IReadOnlyList<string> CanonicalDestinations =
        BrulionRegistries.Destinations.Select(d => d.Id).ToArray();
}

/// <summary>
/// Observable MVVM shell ViewModel driving all 21 <see cref="BrulionDestinationKind"/> views,
/// 6 auxiliary dialogs, 20 <see cref="BrulionSettingsSectionId"/> sections, EN/PL/DE localization,
/// Focus Mode, Nocny 2 / Papier 2 theme tokens, tray/quit-guard coordination, and fail-closed
/// Rust Crypto TCB verification over <see cref="BrulionSession"/>.
/// </summary>
public sealed class BrulionViewModel : INotifyPropertyChanged, IDisposable
{
    private readonly BrulionSession _session;
    private readonly bool _ownsRouter;
    private bool _disposed;

    private BrulionDestinationKind _activeDestinationKind = BrulionDestinationKind.Page;
    private string _activeDestination = "page";
    private BrulionAuxiliaryView? _activeAuxiliaryView;
    private BrulionSettingsSectionId _activeSettingsSection = BrulionSettingsSectionId.Appearance;
    private string _activeSectionJson = "{}";
    private string _activeSectionSummary = "Supported on Windows";
    private bool _activeSectionIsAndroidOnly;
    private string _activeViewPayloadJson = "{}";
    private string _activeVaultPath = "";
    private string _activePageId = "";
    private string _editorContent = "";
    private string _treeJson = "{}";
    private string _searchQuery = "";
    private string _searchResultsJson = "[]";
    private string _tasksJson = "[]";
    private string _eventsJson = "[]";
    private ulong _persistenceRev;
    private bool _isDarkTheme = true;
    private bool _isFocusMode;
    private string _locale = "en";
    private bool _cryptoTcbVerified;
    private string _lastFailClosedNotice = "";
    private string _statusMessage = "Ready";

    public event PropertyChangedEventHandler? PropertyChanged;

    public BrulionHybridRouter? HybridRouter { get; }
    public bool IsRustCryptoAttached => HybridRouter?.IsRustFfiLoaded ?? false;
    public bool IsRustHostEffectAttached => HybridRouter?.IsHostEffectAttached ?? false;
    public BrulionTrayAndQuitCoordinator TrayAndQuit { get; }
    public BrulionWorkspaceDomainViewModel Domain { get; }
    public BrulionAuxiliaryDomainViewModel Auxiliary { get; }
    public BrulionSettingsDomainViewModel SettingsDomain { get; }
    public BrulionVimViewModel Vim { get; }
    public BrulionAgentStreamViewModel Agents { get; }

    public IReadOnlyList<BrulionDestinationDescriptor> Destinations => BrulionRegistries.Destinations;
    public IReadOnlyList<BrulionAuxiliaryDescriptor> AuxiliaryViews => BrulionRegistries.AuxiliaryViews;
    public IReadOnlyList<BrulionSettingsSectionDescriptor> SettingsSections => BrulionRegistries.SettingsSections;
    public IReadOnlyList<BrulionShortcutDescriptor> Shortcuts => BrulionRegistries.Shortcuts;

    public BrulionViewModel(BrulionSession session)
        : this(session, hybridRouter: null, ownsRouter: false)
    {
    }

    public BrulionViewModel(
        BrulionSession session,
        BrulionHybridRouter? hybridRouter,
        bool ownsRouter = false)
    {
        _session = session ?? throw new ArgumentNullException(nameof(session));
        HybridRouter = hybridRouter;
        _ownsRouter = ownsRouter && hybridRouter is not null;
        TrayAndQuit = new BrulionTrayAndQuitCoordinator(_session);
        Domain = new BrulionWorkspaceDomainViewModel(_session);
        Auxiliary = new BrulionAuxiliaryDomainViewModel(_session);
        SettingsDomain = new BrulionSettingsDomainViewModel(_session);
        Vim = new BrulionVimViewModel(_session);
        Agents = new BrulionAgentStreamViewModel(_session);
    }

    public static BrulionViewModel CreateInMemory(BrulionPlatform platform = BrulionPlatform.Windows) =>
        new(BrulionSession.OpenMemory(platform));

    public static BrulionViewModel CreateHybridInMemory(
        BrulionPlatform platform = BrulionPlatform.Windows,
        string? rustFfiLibPath = null) =>
        new(
            BrulionSession.OpenMemory(platform),
            BrulionHybridRouter.TryOpenMemory(platform, rustFfiLibPath),
            ownsRouter: true);

    public BrulionDestinationKind ActiveDestinationKind
    {
        get => _activeDestinationKind;
        private set => SetField(ref _activeDestinationKind, value);
    }

    public string ActiveDestination
    {
        get => _activeDestination;
        set
        {
            if (BrulionRegistries.TryParseDestination(value, out BrulionDestinationDescriptor desc))
            {
                ActiveDestinationKind = desc.Kind;
                SetField(ref _activeDestination, desc.Id);
            }
            else
            {
                SetField(ref _activeDestination, value);
            }
        }
    }

    public BrulionAuxiliaryView? ActiveAuxiliaryView
    {
        get => _activeAuxiliaryView;
        private set => SetField(ref _activeAuxiliaryView, value);
    }

    public BrulionSettingsSectionId ActiveSettingsSection
    {
        get => _activeSettingsSection;
        private set => SetField(ref _activeSettingsSection, value);
    }

    public string ActiveSectionJson
    {
        get => _activeSectionJson;
        private set => SetField(ref _activeSectionJson, value);
    }

    public string ActiveSectionSummary
    {
        get => _activeSectionSummary;
        private set => SetField(ref _activeSectionSummary, value);
    }

    public bool ActiveSectionIsAndroidOnly
    {
        get => _activeSectionIsAndroidOnly;
        private set => SetField(ref _activeSectionIsAndroidOnly, value);
    }

    public string ActiveViewPayloadJson
    {
        get => _activeViewPayloadJson;
        private set => SetField(ref _activeViewPayloadJson, value);
    }

    public string ActiveVaultPath
    {
        get => _activeVaultPath;
        private set => SetField(ref _activeVaultPath, value);
    }

    public string ActivePageId
    {
        get => _activePageId;
        private set => SetField(ref _activePageId, value);
    }

    public string EditorContent
    {
        get => _editorContent;
        set => SetField(ref _editorContent, value);
    }

    public string TreeJson
    {
        get => _treeJson;
        private set => SetField(ref _treeJson, value);
    }

    public string SearchQuery
    {
        get => _searchQuery;
        set => SetField(ref _searchQuery, value);
    }

    public string SearchResultsJson
    {
        get => _searchResultsJson;
        private set => SetField(ref _searchResultsJson, value);
    }

    public string TasksJson
    {
        get => _tasksJson;
        private set => SetField(ref _tasksJson, value);
    }

    public string EventsJson
    {
        get => _eventsJson;
        private set => SetField(ref _eventsJson, value);
    }

    public ulong PersistenceRev
    {
        get => _persistenceRev;
        private set => SetField(ref _persistenceRev, value);
    }

    public bool IsDarkTheme
    {
        get => _isDarkTheme;
        set
        {
            if (SetField(ref _isDarkTheme, value))
            {
                string mode = value ? "dark" : "light";
                string surface = value ? "nocny2" : "papier2";
                _ = _session.UiActionRaw(
                    $"{{\"action\":\"set_theme\",\"mode\":\"{mode}\",\"surface\":\"{surface}\",\"accent\":\"coral\"}}");
                OnPropertyChanged(nameof(SurfaceBackgroundHex));
                OnPropertyChanged(nameof(RailBackgroundHex));
                OnPropertyChanged(nameof(PaneBackgroundHex));
                OnPropertyChanged(nameof(ForegroundHex));
                OnPropertyChanged(nameof(AccentHex));
                OnPropertyChanged(nameof(ThemeName));
            }
        }
    }

    public bool IsFocusMode
    {
        get => _isFocusMode;
        private set => SetField(ref _isFocusMode, value);
    }

    public string Locale
    {
        get => _locale;
        private set => SetField(ref _locale, value);
    }

    public string ThemeName => IsDarkTheme ? "Nocny 2" : "Papier 2";
    public string SurfaceBackgroundHex => IsDarkTheme ? BrulionThemeTokens.Nocny2Bg : BrulionThemeTokens.Papier2Bg;
    public string RailBackgroundHex => IsDarkTheme ? BrulionThemeTokens.Nocny2BgRail : BrulionThemeTokens.Papier2BgRail;
    public string PaneBackgroundHex => IsDarkTheme ? BrulionThemeTokens.Nocny2BgPane : BrulionThemeTokens.Papier2BgPane;
    public string ForegroundHex => IsDarkTheme ? BrulionThemeTokens.Nocny2Fg : BrulionThemeTokens.Papier2Fg;
    public string AccentHex => IsDarkTheme ? BrulionThemeTokens.Nocny2Accent : BrulionThemeTokens.Papier2Accent;

    public bool CryptoTcbVerified
    {
        get => _cryptoTcbVerified;
        private set
        {
            if (SetField(ref _cryptoTcbVerified, value))
            {
                OnPropertyChanged(nameof(CryptoTcbBannerText));
            }
        }
    }

    public string CryptoTcbBannerText => IsRustCryptoAttached
        ? IsRustHostEffectAttached
            ? "E2EE, App Lock & native HostEffects routed directly to audited Rust FFI (ABI v1)."
            : "E2EE & App Lock routed directly to audited Rust FFI (ABI v1)."
        : CryptoTcbVerified
            ? "E2EE & App Lock routed fail-closed to audited Rust FFI (contracts/brulion_ffi.h)."
            : "Crypto TCB verification pending — encrypted note actions stay fail-closed.";

    public string LastFailClosedNotice
    {
        get => _lastFailClosedNotice;
        private set => SetField(ref _lastFailClosedNotice, value);
    }

    public string StatusMessage
    {
        get => _statusMessage;
        private set => SetField(ref _statusMessage, value);
    }

    public string UiStateJson() => _session.UiState();

    public string LocalizedString(string key, ulong? count = null) =>
        BrulionNative.I18nTranslate(Locale, key, count);

    public string GetDestinationLabel(BrulionDestinationKind kind)
    {
        BrulionDestinationDescriptor desc = BrulionRegistries.GetDestination(kind);
        return BrulionNative.I18nTranslate(Locale, desc.I18nKey);
    }

    public BrulionRpcResponse SetLocale(string locale)
    {
        BrulionRpcResponse resp = _session.UiActionRaw(
            $"{{\"action\":\"set_locale\",\"locale\":\"{EscapeJson(locale)}\"}}");
        if (resp.IsOk)
        {
            Locale = locale.Trim().ToLowerInvariant() switch
            {
                var l when l.StartsWith("pl", StringComparison.Ordinal) => "pl",
                var l when l.StartsWith("de", StringComparison.Ordinal) => "de",
                _ => "en",
            };
            StatusMessage = $"Locale: {Locale} ({GetDestinationLabel(ActiveDestinationKind)})";
        }
        return resp;
    }

    public BrulionRpcResponse SetFocusMode(bool enabled)
    {
        string token = enabled ? "true" : "false";
        BrulionRpcResponse resp = _session.UiActionRaw($"{{\"action\":\"set_focus_mode\",\"enabled\":{token}}}");
        if (resp.IsOk)
        {
            IsFocusMode = enabled;
            StatusMessage = enabled
                ? LocalizedString("shell.focus_mode")
                : LocalizedString("shell.exit_focus_mode");
        }
        return resp;
    }

    public BrulionRpcResponse ToggleFocusMode() => SetFocusMode(!IsFocusMode);

    public BrulionRpcResponse NavigateTo(BrulionDestinationKind kind, string? pagePath = null)
    {
        BrulionDestinationDescriptor desc = BrulionRegistries.GetDestination(kind);
        string navPayload = string.IsNullOrWhiteSpace(pagePath)
            ? $"{{\"action\":\"navigate\",\"destination\":\"{desc.Id}\"}}"
            : $"{{\"action\":\"navigate\",\"destination\":\"{desc.Id}\",\"page_path\":\"{EscapeJson(pagePath)}\"}}";
        BrulionRpcResponse navResp = _session.UiActionRaw(navPayload);
        if (!navResp.IsOk)
        {
            return navResp;
        }

        ActiveDestinationKind = desc.Kind;
        SetField(ref _activeDestination, desc.Id, nameof(ActiveDestination));
        LastFailClosedNotice = "";

        BrulionRpcResponse dataResp = Domain.LoadDestinationData(
            kind,
            string.IsNullOrWhiteSpace(pagePath) ? ActivePageId : pagePath,
            searchQuery: SearchQuery);

        ActiveViewPayloadJson = dataResp.Json;
        RecordFailClosedIfAny(desc.Id, dataResp);

        if (kind == BrulionDestinationKind.Settings)
        {
            _ = SelectSettingsSection(ActiveSettingsSection);
        }

        StatusMessage = dataResp.IsOk
            ? $"{GetDestinationLabel(kind)} ({desc.PrimaryBackingCall})"
            : $"{GetDestinationLabel(kind)}: fail-closed ({dataResp.ExtractErrorCode() ?? dataResp.Status.ToString()})";
        return dataResp;
    }

    public BrulionRpcResponse OpenAuxiliary(BrulionAuxiliaryView view)
    {
        BrulionAuxiliaryDescriptor desc = BrulionRegistries.GetAuxiliary(view);
        _ = _session.UiActionRaw(
            $"{{\"action\":\"push_overlay\",\"id\":\"{desc.Id}\",\"kind\":\"modal\",\"blocking\":true}}");
        ActiveAuxiliaryView = view;
        LastFailClosedNotice = "";

        BrulionRpcResponse resp = Auxiliary.OpenAuxiliary(view);
        ActiveViewPayloadJson = resp.Json;
        RecordFailClosedIfAny(desc.Id, resp);
        StatusMessage = resp.IsOk
            ? $"{desc.Title} opened"
            : $"{desc.Title}: fail-closed ({resp.ExtractErrorCode() ?? resp.Status.ToString()})";
        return resp;
    }

    public void CloseAuxiliary()
    {
        if (ActiveAuxiliaryView is BrulionAuxiliaryView current)
        {
            BrulionAuxiliaryDescriptor desc = BrulionRegistries.GetAuxiliary(current);
            _ = _session.UiActionRaw($"{{\"action\":\"remove_overlay\",\"id\":\"{desc.Id}\"}}");
        }
        ActiveAuxiliaryView = null;
        StatusMessage = $"Returned to {GetDestinationLabel(ActiveDestinationKind)}";
    }

    public BrulionSettingsSectionSnapshot SelectSettingsSection(BrulionSettingsSectionId section)
    {
        ActiveSettingsSection = section;
        LastFailClosedNotice = "";
        BrulionSettingsSectionSnapshot snap = SettingsDomain.LoadSection(section);
        ActiveSectionJson = snap.Response.Json;
        ActiveSectionSummary = snap.DisplaySummary;
        ActiveSectionIsAndroidOnly = snap.IsAndroidOnly;
        if (!snap.IsAndroidOnly)
        {
            RecordFailClosedIfAny($"settings.{snap.Descriptor.Id}", snap.Response);
        }
        StatusMessage = snap.IsAndroidOnly
            ? "Android settings are Android-only on Windows."
            : $"Settings: {snap.Descriptor.Title}";
        return snap;
    }

    public string CreateVault(string vaultPath)
    {
        string payload = $"{{\"path\":\"{EscapeJson(vaultPath)}\"}}";
        string json = _session.Rpc("vault.create", payload);
        ActiveVaultPath = vaultPath;
        RefreshState();
        StatusMessage = $"Vault created: {vaultPath}";
        return json;
    }

    public string OpenVault(string vaultPath)
    {
        string payload = $"{{\"path\":\"{EscapeJson(vaultPath)}\"}}";
        string json = _session.Rpc("vault.open", payload);
        ActiveVaultPath = vaultPath;
        RefreshState();
        StatusMessage = $"Vault opened: {vaultPath}";
        return json;
    }

    public string CreatePage(string pagePath, string content)
    {
        string payload = $"{{\"path\":\"{EscapeJson(pagePath)}\",\"content\":\"{EscapeJson(content)}\"}}";
        string json = _session.Rpc("page.create", payload);
        ActivePageId = pagePath;
        EditorContent = content;
        RefreshState();
        StatusMessage = $"Created {pagePath}";
        return json;
    }

    public string ReadPage(string pageId)
    {
        string payload = $"{{\"pageId\":\"{EscapeJson(pageId)}\"}}";
        string json = _session.Rpc("page.read", payload);
        ActivePageId = pageId;
        StatusMessage = $"Loaded {pageId}";
        return json;
    }

    public string SaveActivePage()
    {
        if (string.IsNullOrWhiteSpace(ActivePageId))
        {
            throw new InvalidOperationException("No active page selected.");
        }
        string payload = $"{{\"pageId\":\"{EscapeJson(ActivePageId)}\",\"content\":\"{EscapeJson(EditorContent)}\"}}";
        string json = _session.Rpc("page.write", payload);
        RefreshState();
        StatusMessage = $"Saved {ActivePageId}";
        return json;
    }

    public string OpenJournal(string isoDate)
    {
        ActiveDestinationKind = BrulionDestinationKind.Journal;
        SetField(ref _activeDestination, "journal", nameof(ActiveDestination));
        string payload = $"{{\"date\":\"{EscapeJson(isoDate)}\"}}";
        string json = _session.Rpc("journal.dayPage", payload);
        RefreshState();
        StatusMessage = $"Opened journal {isoDate}";
        return json;
    }

    public string Search(string query)
    {
        SearchQuery = query;
        string payload = $"{{\"query\":\"{EscapeJson(query)}\"}}";
        string json = _session.Rpc("search.query", payload);
        SearchResultsJson = json;
        StatusMessage = $"Search completed for '{query}'";
        return json;
    }

    public string ToggleTask(string pageId, ulong lineIdx)
    {
        string payload = $"{{\"pageId\":\"{EscapeJson(pageId)}\",\"lineIdx\":{lineIdx}}}";
        string json = _session.Rpc("tasks.toggle", payload);
        RefreshState();
        StatusMessage = $"Toggled task {pageId}:{lineIdx}";
        return json;
    }

    public bool VerifyCryptoTcb()
    {
        bool ok = _session.VerifyRustCryptoTcb();
        CryptoTcbVerified = ok;
        StatusMessage = ok ? "Rust Crypto TCB verified (fail-closed)" : "Rust Crypto TCB check FAILED";
        return ok;
    }

    public BrulionRpcResponse CallCryptoRpc(string method, string paramsJson = "{}")
    {
        if (!BrulionHybridRouter.IsRustCryptoMethod(method))
        {
            throw new ArgumentException(
                $"Method '{method}' is not an encryption.* or lock.* crypto RPC.",
                nameof(method));
        }
        if (HybridRouter is not null)
        {
            return HybridRouter.RouteCryptoRpc(method, paramsJson);
        }
        // Fail closed without hitting Blood when no hybrid router is attached.
        string trimmed = method.Trim();
        string msg =
            $"RPC '{trimmed}' requires audited Rust brulion_platform_ffi (set {BrulionHybridRouter.RustFfiEnvVar}).";
        return new BrulionRpcResponse(
            BrulionStatus.RpcError,
            $"{{\"code\":\"delegate_rust_ffi\",\"error_code\":\"delegate_rust_ffi\",\"message\":\"{EscapeJson(msg)}\"}}");
    }

    public BrulionRpcResponse CallRawRpc(string method, string paramsJson = "{}")
    {
        if (HybridRouter is not null && BrulionHybridRouter.IsRustCryptoMethod(method))
        {
            return HybridRouter.RouteCryptoRpc(method, paramsJson);
        }
        return _session.RpcRaw(method, paramsJson);
    }

    public BrulionRpcResponse CallRawHost(string command, string paramsJson = "{}")
    {
        BrulionRpcResponse resp = _session.HostCallRaw(command, paramsJson);
        RecordFailClosedIfAny(command, resp);
        return resp;
    }

    public BrulionRpcResponse CallHostEffect(string effectKind, string payloadJson = "{}")
    {
        if (string.IsNullOrWhiteSpace(effectKind))
        {
            throw new ArgumentException("Host effect kind must be non-empty.", nameof(effectKind));
        }
        string trimmed = effectKind.Trim();
        BrulionRpcResponse resp = HybridRouter is not null
            ? HybridRouter.ExecuteHostEffect(trimmed, payloadJson)
            : BrulionHybridRouter.FailClosedHostEffectResponse(trimmed, loadError: null);
        RecordFailClosedIfAny(trimmed, resp);
        return resp;
    }

    public string PollEvents()
    {
        string ev = _session.PollEvents();
        EventsJson = ev;
        return ev;
    }

    public void RefreshState()
    {
        TreeJson = _session.Rpc("tree.list", "{}");
        TasksJson = _session.Rpc("tasks.list", "{\"includeDone\":true}");
        PersistenceRev = _session.PersistenceRev();
    }

    public static string EscapeJson(string input)
    {
        if (string.IsNullOrEmpty(input))
        {
            return string.Empty;
        }
        var sb = new StringBuilder(input.Length + 8);
        foreach (char ch in input)
        {
            switch (ch)
            {
                case '"': sb.Append("\\\""); break;
                case '\\': sb.Append("\\\\"); break;
                case '\b': sb.Append("\\b"); break;
                case '\f': sb.Append("\\f"); break;
                case '\n': sb.Append("\\n"); break;
                case '\r': sb.Append("\\r"); break;
                case '\t': sb.Append("\\t"); break;
                default:
                    if (ch < 0x20)
                    {
                        sb.Append("\\u");
                        sb.Append(((int)ch).ToString("x4"));
                    }
                    else
                    {
                        sb.Append(ch);
                    }
                    break;
            }
        }
        return sb.ToString();
    }

    public void Dispose()
    {
        if (_disposed)
        {
            return;
        }
        _disposed = true;
        if (_ownsRouter)
        {
            HybridRouter?.Dispose();
        }
        _session.Dispose();
    }

    private void RecordFailClosedIfAny(string operation, BrulionRpcResponse response)
    {
        if (response.IsFailClosedBoundary)
        {
            string code = response.ExtractErrorCode() ?? "fail_closed";
            string msg = response.ExtractErrorMessage() ?? "Requires audited host runtime.";
            LastFailClosedNotice = $"{operation}: {code} — {msg}";
        }
    }

    private bool SetField<T>(ref T field, T value, [CallerMemberName] string? propertyName = null)
    {
        if (EqualityComparer<T>.Default.Equals(field, value))
        {
            return false;
        }
        field = value;
        OnPropertyChanged(propertyName);
        return true;
    }

    private void OnPropertyChanged([CallerMemberName] string? propertyName = null) =>
        PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(propertyName));
}
