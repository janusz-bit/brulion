using System;
using System.Collections.Generic;
using System.ComponentModel;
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
    [
        "Notes", "Journal", "Calendar", "Tasks", "Habits", "Flashcards",
        "Gym", "Graph", "Canvas", "Bases", "Code", "Search", "Settings",
    ];
}

/// <summary>
/// Observable MVVM shell ViewModel driving Notes, Journal, Tasks, Search, Events,
/// theme toggling, and fail-closed Rust Crypto TCB verification over <see cref="BrulionSession"/>.
/// </summary>
public sealed class BrulionViewModel : INotifyPropertyChanged, IDisposable
{
    private readonly BrulionSession _session;
    private bool _disposed;

    private string _activeDestination = "Notes";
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
    private bool _cryptoTcbVerified;
    private string _statusMessage = "Ready";

    public event PropertyChangedEventHandler? PropertyChanged;

    public BrulionViewModel(BrulionSession session)
    {
        _session = session ?? throw new ArgumentNullException(nameof(session));
    }

    public static BrulionViewModel CreateInMemory(BrulionPlatform platform = BrulionPlatform.Windows) =>
        new(BrulionSession.OpenMemory(platform));

    public string ActiveDestination
    {
        get => _activeDestination;
        set => SetField(ref _activeDestination, value);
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
                OnPropertyChanged(nameof(SurfaceBackgroundHex));
                OnPropertyChanged(nameof(AccentHex));
            }
        }
    }

    public string SurfaceBackgroundHex => IsDarkTheme ? BrulionThemeTokens.Nocny2Bg : BrulionThemeTokens.Papier2Bg;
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

    public string CryptoTcbBannerText => CryptoTcbVerified
        ? "E2EE & App Lock routed fail-closed to audited Rust FFI (contracts/brulion_ffi.h)."
        : "Crypto TCB verification pending — encrypted note actions stay fail-closed.";

    public string StatusMessage
    {
        get => _statusMessage;
        private set => SetField(ref _statusMessage, value);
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
        ActiveDestination = "Journal";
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

    public BrulionRpcResponse CallRawRpc(string method, string paramsJson = "{}") =>
        _session.RpcRaw(method, paramsJson);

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
        _session.Dispose();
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
