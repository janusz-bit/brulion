using System;
using System.Collections.Generic;
using System.Collections.ObjectModel;
using System.ComponentModel;
using System.Linq;
using System.Runtime.CompilerServices;
using System.Text;
using System.Text.Json;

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
/// dirty-buffer protection, overlay/Escape focus tracking, Focus Mode, Nocny 2 / Papier 2 theme
/// tokens, tray/quit-guard coordination, and fail-closed Rust Crypto TCB + App Lock integration
/// over <see cref="BrulionSession"/>.
/// </summary>
public sealed class BrulionViewModel : INotifyPropertyChanged, IDisposable
{
    private readonly BrulionSession _session;
    private readonly bool _ownsRouter;
    private bool _disposed;

    private BrulionDestinationKind _activeDestinationKind = BrulionDestinationKind.Page;
    private string _activeDestination = "page";
    private BrulionAuxiliaryView? _activeAuxiliaryView;
    private bool _isCommandPaletteOpen;
    private BrulionSettingsSectionId _activeSettingsSection = BrulionSettingsSectionId.Appearance;
    private string _activeSectionJson = "{}";
    private string _activeSectionSummary = "Supported on Windows";
    private bool _activeSectionIsAndroidOnly;
    private string _activeViewPayloadJson = "{}";
    private string _activeVaultPath = "";
    private string _activePageId = "";
    private string _editorContent = "";
    private string _lastSavedEditorContent = "";
    private bool _isEditorDirty;
    private bool _mainWindowDirtyHold;
    private string _treeJson = "{}";
    private string _searchQuery = "";
    private string _searchResultsJson = "[]";
    private string _tasksJson = "[]";
    private string _eventsJson = "[]";
    private ulong _persistenceRev;
    private bool _isDarkTheme = true;
    private bool _isFocusMode;
    private bool _isAppLocked;
    private bool _closeToTray;
    private string _locale = "en";
    private bool _cryptoTcbVerified;
    private string _lastFailClosedNotice = "";
    private string _liveAnnouncementText = "";
    private string _appLockAnnouncement = "";
    private string _appLockErrorText = "";
    private string _statusMessage = "Ready";
    private string _focusTargetAutomationId = "editor.body";
    private string _previousFocusAutomationId = "editor.body";

    // Typed interactive domain view state (replaces raw JSON display bindings)
    private readonly HashSet<string> _expandedFolders = new(StringComparer.OrdinalIgnoreCase);
    private readonly HashSet<string> _knownFolders = new(StringComparer.OrdinalIgnoreCase);
    private IReadOnlyList<string> _rawFolders = [];
    private IReadOnlyList<string> _rawPages = [];
    private string _selectedTag = "";
    private BrulionFlashcardModel? _currentFlashcard;
    private bool _isFlashcardAnswerRevealed;
    private BrulionGymSummaryModel _gymSummary = new(0, 0, null, string.Empty, null, [], []);
    private BrulionCanvasDocModel? _selectedCanvas;
    private BrulionBaseResultModel? _selectedBaseResult;
    private BrulionGraphDataModel _graphData = new([], []);
    private BrulionAgentThreadModel? _selectedAgentThread;
    private BrulionPdfInfoModel? _pdfInfo;
    private BrulionWebViewerStatusModel? _webViewerStatus;
    private string _webViewerUrl = "https://example.invalid/preview.png";
    private BrulionEngineStatusModel? _engineStatus;
    private string _scanStatusMessage = "";

    public ObservableCollection<BrulionTreeItemModel> TreeItems { get; } = [];
    public ObservableCollection<BrulionPageMetaModel> AllPages { get; } = [];
    public ObservableCollection<BrulionSearchHitModel> SearchHits { get; } = [];
    public ObservableCollection<BrulionTagItemModel> Tags { get; } = [];
    public ObservableCollection<string> TagMatchingPages { get; } = [];
    public ObservableCollection<BrulionCalendarItemModel> CalendarItems { get; } = [];
    public ObservableCollection<BrulionTaskItemModel> Tasks { get; } = [];
    public ObservableCollection<BrulionFlashcardModel> Flashcards { get; } = [];
    public ObservableCollection<BrulionHabitSummaryModel> Habits { get; } = [];
    public ObservableCollection<BrulionCanvasSummaryModel> Canvases { get; } = [];
    public ObservableCollection<BrulionBaseSummaryModel> Bases { get; } = [];
    public ObservableCollection<BrulionAttachmentModel> Attachments { get; } = [];
    public ObservableCollection<BrulionAgentThreadModel> AgentThreads { get; } = [];
    public ObservableCollection<BrulionProjectModel> Projects { get; } = [];
    public ObservableCollection<BrulionExtensionModel> Extensions { get; } = [];
    public ObservableCollection<BrulionExtensionContributionModel> ExtensionContributions { get; } = [];
    public ObservableCollection<BrulionBackupItemModel> Backups { get; } = [];
    public ObservableCollection<BrulionDiagLogModel> DiagLogs { get; } = [];
    public ObservableCollection<BrulionSettingsEntryModel> SettingsEntries { get; } = [];
    public ObservableCollection<BrulionEventEntryModel> Events { get; } = [];

    /// <summary>Optional test-only hook to simulate transient save errors without faking production handlers.</summary>
    internal Func<string, string, BrulionRpcResponse>? SavePageOverride { get; set; }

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

    public static BrulionViewModel CreateDisk(
        string configDir,
        string dataDir,
        BrulionPlatform platform = BrulionPlatform.Windows) =>
        new(BrulionSession.OpenDisk(
            NormalizeVaultRootPath(configDir),
            NormalizeVaultRootPath(dataDir),
            platform));

    public static BrulionViewModel CreateHybridDisk(
        string configDir,
        string dataDir,
        BrulionPlatform platform = BrulionPlatform.Windows,
        string? rustFfiLibPath = null)
    {
        string cfgAbi = NormalizeVaultRootPath(configDir);
        string dataAbi = NormalizeVaultRootPath(dataDir);
        return new(
            BrulionSession.OpenDisk(cfgAbi, dataAbi, platform),
            BrulionHybridRouter.TryOpenDisk(cfgAbi, dataAbi, platform, rustFfiLibPath),
            ownsRouter: true);
    }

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

    public bool IsCommandPaletteOpen
    {
        get => _isCommandPaletteOpen;
        private set => SetField(ref _isCommandPaletteOpen, value);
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
        set
        {
            string normalized = value ?? string.Empty;
            if (SetField(ref _editorContent, normalized))
            {
                SyncDirtyBufferState();
            }
        }
    }

    public bool IsEditorDirty
    {
        get => _isEditorDirty;
        private set => SetField(ref _isEditorDirty, value);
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
                LiveAnnouncementText = FormatLocalizedThemeAnnouncement();
            }
        }
    }

    public bool IsFocusMode
    {
        get => _isFocusMode;
        private set => SetField(ref _isFocusMode, value);
    }

    public bool IsAppLocked
    {
        get => _isAppLocked;
        private set => SetField(ref _isAppLocked, value);
    }

    public bool CloseToTray
    {
        get => _closeToTray;
        private set => SetField(ref _closeToTray, value);
    }

    public string Locale
    {
        get => _locale;
        private set => SetField(ref _locale, value);
    }

    public string FocusTargetAutomationId
    {
        get => _focusTargetAutomationId;
        private set => SetField(ref _focusTargetAutomationId, value);
    }

    public string PreviousFocusAutomationId
    {
        get => _previousFocusAutomationId;
        private set => SetField(ref _previousFocusAutomationId, value);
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

    public string CryptoTcbBannerText => Locale switch
    {
        "pl" => IsRustCryptoAttached
            ? IsRustHostEffectAttached
                ? "Szyfrowanie E2EE, blokada aplikacji i HostEffects działają przez zweryfikowany moduł Rust FFI (ABI v1)."
                : "Szyfrowanie E2EE i blokada aplikacji działają przez zweryfikowany moduł Rust FFI (ABI v1)."
            : CryptoTcbVerified
                ? "Szyfrowanie E2EE i blokada aplikacji działają w trybie fail-closed przez Rust FFI (contracts/brulion_ffi.h)."
                : "Weryfikacja kryptografii w toku — akcje szyfrowanych notatek pozostają bezpiecznie zablokowane.",
        "de" => IsRustCryptoAttached
            ? IsRustHostEffectAttached
                ? "E2EE, App-Sperre und native HostEffects laufen direkt über geprüftes Rust-FFI (ABI v1)."
                : "E2EE und App-Sperre laufen direkt über geprüftes Rust-FFI (ABI v1)."
            : CryptoTcbVerified
                ? "E2EE und App-Sperre werden Fail-Closed an geprüftes Rust-FFI delegiert (contracts/brulion_ffi.h)."
                : "Krypto-TCB-Prüfung ausstehend — verschlüsselte Notizaktionen bleiben gesperrt.",
        _ => IsRustCryptoAttached
            ? IsRustHostEffectAttached
                ? "E2EE, App Lock & native HostEffects routed directly to audited Rust FFI (ABI v1)."
                : "E2EE & App Lock routed directly to audited Rust FFI (ABI v1)."
            : CryptoTcbVerified
                ? "E2EE & App Lock routed fail-closed to audited Rust FFI (contracts/brulion_ffi.h)."
                : "Crypto TCB verification pending — encrypted note actions stay fail-closed.",
    };

    public string LastFailClosedNotice
    {
        get => _lastFailClosedNotice;
        private set => SetField(ref _lastFailClosedNotice, value);
    }

    public string LiveAnnouncementText
    {
        get => _liveAnnouncementText;
        private set => SetField(ref _liveAnnouncementText, value);
    }

    public string AppLockAnnouncement
    {
        get => _appLockAnnouncement;
        private set => SetField(ref _appLockAnnouncement, value);
    }

    public string AppLockErrorText
    {
        get => _appLockErrorText;
        private set => SetField(ref _appLockErrorText, value);
    }

    public string StatusMessage
    {
        get => _statusMessage;
        private set => SetField(ref _statusMessage, value);
    }

    public string SelectedTag
    {
        get => _selectedTag;
        private set => SetField(ref _selectedTag, value);
    }

    public BrulionFlashcardModel? CurrentFlashcard
    {
        get => _currentFlashcard;
        private set => SetField(ref _currentFlashcard, value);
    }

    public bool IsFlashcardAnswerRevealed
    {
        get => _isFlashcardAnswerRevealed;
        private set => SetField(ref _isFlashcardAnswerRevealed, value);
    }

    public BrulionGymSummaryModel GymSummary
    {
        get => _gymSummary;
        private set => SetField(ref _gymSummary, value);
    }

    public BrulionCanvasDocModel? SelectedCanvas
    {
        get => _selectedCanvas;
        private set => SetField(ref _selectedCanvas, value);
    }

    public BrulionBaseResultModel? SelectedBaseResult
    {
        get => _selectedBaseResult;
        private set => SetField(ref _selectedBaseResult, value);
    }

    public BrulionGraphDataModel GraphData
    {
        get => _graphData;
        private set => SetField(ref _graphData, value);
    }

    public BrulionAgentThreadModel? SelectedAgentThread
    {
        get => _selectedAgentThread;
        private set => SetField(ref _selectedAgentThread, value);
    }

    public BrulionPdfInfoModel? PdfInfo
    {
        get => _pdfInfo;
        private set => SetField(ref _pdfInfo, value);
    }

    public BrulionWebViewerStatusModel? WebViewerStatus
    {
        get => _webViewerStatus;
        private set => SetField(ref _webViewerStatus, value);
    }

    public string WebViewerUrl
    {
        get => _webViewerUrl;
        set => SetField(ref _webViewerUrl, value ?? string.Empty);
    }

    public BrulionEngineStatusModel? EngineStatus
    {
        get => _engineStatus;
        private set => SetField(ref _engineStatus, value);
    }

    public string ScanStatusMessage
    {
        get => _scanStatusMessage;
        private set => SetField(ref _scanStatusMessage, value);
    }

    public string UiStateJson() => _session.UiState();

    public string LocalizedString(string key, ulong? count = null) =>
        BrulionNative.I18nTranslate(Locale, key, count);

    public string GetDestinationLabel(BrulionDestinationKind kind)
    {
        BrulionDestinationDescriptor desc = BrulionRegistries.GetDestination(kind);
        return BrulionNative.I18nTranslate(Locale, desc.I18nKey);
    }

    public string GetDestinationAutomationName(BrulionDestinationKind kind) =>
        BrulionRegistries.GetLocalizedDestinationAutomationName(kind, Locale);

    public string GetAuxiliaryTitle(BrulionAuxiliaryView view) =>
        BrulionRegistries.GetLocalizedAuxiliaryTitle(view, Locale);

    public string GetAuxiliaryAutomationName(BrulionAuxiliaryView view) =>
        BrulionRegistries.GetLocalizedAuxiliaryAutomationName(view, Locale);

    public string GetSettingsSectionTitle(BrulionSettingsSectionId section) =>
        BrulionRegistries.GetLocalizedSettingsSectionTitle(section, Locale);

    public string GetSettingsSectionAutomationName(BrulionSettingsSectionId section) =>
        BrulionRegistries.GetLocalizedSettingsSectionAutomationName(section, Locale);

    public string GetControlLabel(string automationId) =>
        BrulionRegistries.GetLocalizedControlLabel(automationId, Locale);

    public string GetControlAutomationName(string automationId) =>
        BrulionRegistries.GetLocalizedControlAutomationName(automationId, Locale);

    public string GetControlHelpText(string automationId) =>
        BrulionRegistries.GetLocalizedControlHelpText(automationId, Locale);

    public BrulionRpcResponse SetLocale(string locale)
    {
        BrulionRpcResponse resp = _session.UiActionRaw(
            $"{{\"action\":\"set_locale\",\"locale\":\"{EscapeJson(locale)}\"}}");
        if (resp.IsOk)
        {
            Locale = BrulionRegistries.NormalizeLocale(locale);
            OnPropertyChanged(nameof(CryptoTcbBannerText));
            if (IsAppLocked)
            {
                AppLockAnnouncement = LocalizedString("lock.app_locked_title");
            }
            LiveAnnouncementText = Locale switch
            {
                "pl" => $"Język interfejsu: Polski ({GetDestinationLabel(ActiveDestinationKind)})",
                "de" => $"Oberflächensprache: Deutsch ({GetDestinationLabel(ActiveDestinationKind)})",
                _ => $"Interface language: English ({GetDestinationLabel(ActiveDestinationKind)})",
            };
            StatusMessage = $"Locale: {Locale} ({GetDestinationLabel(ActiveDestinationKind)})";
        }
        return resp;
    }

    public BrulionRpcResponse SetFocusMode(bool enabled)
    {
        if (IsAppLocked)
        {
            return AppLockedResponse("set_focus_mode");
        }
        string token = enabled ? "true" : "false";
        BrulionRpcResponse resp = _session.UiActionRaw($"{{\"action\":\"set_focus_mode\",\"enabled\":{token}}}");
        if (resp.IsOk)
        {
            IsFocusMode = enabled;
            string label = enabled
                ? LocalizedString("shell.focus_mode")
                : LocalizedString("shell.exit_focus_mode");
            StatusMessage = label;
            LiveAnnouncementText = label;
        }
        return resp;
    }

    public BrulionRpcResponse ToggleFocusMode() => SetFocusMode(!IsFocusMode);

    public BrulionRpcResponse SetCloseToTray(bool enabled)
    {
        BrulionRpcResponse resp = TrayAndQuit.SetCloseToTray(enabled);
        if (resp.IsOk)
        {
            CloseToTray = enabled;
            LiveAnnouncementText = Locale switch
            {
                "pl" => enabled ? "Zamykanie do zasobnika włączone." : "Zamykanie do zasobnika wyłączone.",
                "de" => enabled ? "In den Infobereich schließen aktiviert." : "In den Infobereich schließen deaktiviert.",
                _ => enabled ? "Close to system tray enabled." : "Close to system tray disabled.",
            };
        }
        return resp;
    }

    public BrulionRpcResponse NavigateTo(BrulionDestinationKind kind, string? pagePath = null)
    {
        if (IsAppLocked)
        {
            FocusTargetAutomationId = "lock.pinInput";
            return AppLockedResponse("navigate");
        }

        string? normalizedPagePath = string.IsNullOrWhiteSpace(pagePath)
            ? null
            : NormalizeNotePath(pagePath);

        if (kind == BrulionDestinationKind.Page
            && normalizedPagePath is not null
            && !string.Equals(normalizedPagePath, ActivePageId, StringComparison.Ordinal))
        {
            FlushDirtyEditorIfNeeded();
        }

        BrulionDestinationDescriptor desc = BrulionRegistries.GetDestination(kind);
        string navPayload = normalizedPagePath is null
            ? $"{{\"action\":\"navigate\",\"destination\":\"{desc.Id}\"}}"
            : $"{{\"action\":\"navigate\",\"destination\":\"{desc.Id}\",\"page_path\":\"{EscapeJson(normalizedPagePath)}\"}}";
        BrulionRpcResponse navResp = _session.UiActionRaw(navPayload);
        if (!navResp.IsOk)
        {
            return navResp;
        }

        ActiveDestinationKind = desc.Kind;
        SetField(ref _activeDestination, desc.Id, nameof(ActiveDestination));
        LastFailClosedNotice = "";

        string targetPage = normalizedPagePath ?? ActivePageId;
        BrulionRpcResponse dataResp = Domain.LoadDestinationData(
            kind,
            targetPage,
            searchQuery: SearchQuery);

        ActiveViewPayloadJson = dataResp.Json;
        ApplyDestinationData(kind, targetPage, dataResp);
        RecordFailClosedIfAny(desc.Id, dataResp);

        if (kind == BrulionDestinationKind.Page && dataResp.IsOk && !string.IsNullOrWhiteSpace(targetPage))
        {
            ApplyLoadedPageContent(targetPage, dataResp.Json);
            FocusTargetAutomationId = "editor.body";
        }
        else if (kind == BrulionDestinationKind.Search)
        {
            FocusTargetAutomationId = "pane.searchBox";
        }
        else if (kind == BrulionDestinationKind.Settings)
        {
            _ = SelectSettingsSection(ActiveSettingsSection);
            FocusTargetAutomationId = "settings.sectionList";
        }

        StatusMessage = dataResp.IsOk
            ? $"{GetDestinationLabel(kind)} ({desc.PrimaryBackingCall})"
            : $"{GetDestinationLabel(kind)}: fail-closed ({dataResp.ExtractErrorCode() ?? dataResp.Status.ToString()})";
        return dataResp;
    }

    public bool OpenCommandPalette()
    {
        if (IsAppLocked)
        {
            FocusTargetAutomationId = "lock.pinInput";
            return false;
        }
        if (!IsCommandPaletteOpen)
        {
            PreviousFocusAutomationId = string.IsNullOrWhiteSpace(FocusTargetAutomationId)
                ? "editor.body"
                : FocusTargetAutomationId;
        }
        _ = _session.UiActionRaw(
            "{\"action\":\"push_overlay\",\"id\":\"command.palette\",\"kind\":\"palette\",\"blocking\":true}");
        IsCommandPaletteOpen = true;
        FocusTargetAutomationId = "pane.searchBox";
        StatusMessage = LocalizedString("shell.quick_open");
        return true;
    }

    public BrulionRpcResponse OpenAuxiliary(BrulionAuxiliaryView view)
    {
        if (IsAppLocked)
        {
            FocusTargetAutomationId = "lock.pinInput";
            return AppLockedResponse($"open_auxiliary.{view}");
        }

        BrulionAuxiliaryDescriptor desc = BrulionRegistries.GetAuxiliary(view);
        if (ActiveAuxiliaryView is null && !IsCommandPaletteOpen)
        {
            PreviousFocusAutomationId = string.IsNullOrWhiteSpace(FocusTargetAutomationId)
                ? "editor.body"
                : FocusTargetAutomationId;
        }
        _ = _session.UiActionRaw(
            $"{{\"action\":\"push_overlay\",\"id\":\"{desc.Id}\",\"kind\":\"modal\",\"blocking\":true}}");
        ActiveAuxiliaryView = view;
        FocusTargetAutomationId = desc.AutomationId;
        LastFailClosedNotice = "";

        BrulionRpcResponse resp = Auxiliary.OpenAuxiliary(view);
        ActiveViewPayloadJson = resp.Json;
        ApplyAuxiliaryData(view, resp);
        RecordFailClosedIfAny(desc.Id, resp);
        string title = GetAuxiliaryTitle(view);
        StatusMessage = resp.IsOk
            ? $"{title} opened"
            : $"{title}: fail-closed ({resp.ExtractErrorCode() ?? resp.Status.ToString()})";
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
        if (!IsAppLocked)
        {
            FocusTargetAutomationId = string.IsNullOrWhiteSpace(PreviousFocusAutomationId)
                ? "editor.body"
                : PreviousFocusAutomationId;
        }
        StatusMessage = $"Returned to {GetDestinationLabel(ActiveDestinationKind)}";
    }

    /// <summary>
    /// Handles <c>Escape</c> accelerator dismissal: closes command palette, active auxiliary
    /// dialog, or Focus Mode and restores focus cleanly. Never dismisses an active App Lock cover.
    /// </summary>
    public bool DismissActiveOverlay()
    {
        if (IsAppLocked)
        {
            FocusTargetAutomationId = "lock.pinInput";
            return false;
        }

        if (IsCommandPaletteOpen)
        {
            _ = _session.UiActionRaw("{\"action\":\"remove_overlay\",\"id\":\"command.palette\"}");
            IsCommandPaletteOpen = false;
            FocusTargetAutomationId = string.IsNullOrWhiteSpace(PreviousFocusAutomationId)
                ? "editor.body"
                : PreviousFocusAutomationId;
            LiveAnnouncementText = Locale switch
            {
                "pl" => "Zamknięto paletę poleceń.",
                "de" => "Befehlspalette geschlossen.",
                _ => "Command palette dismissed.",
            };
            StatusMessage = LiveAnnouncementText;
            return true;
        }

        if (ActiveAuxiliaryView is BrulionAuxiliaryView aux)
        {
            string title = GetAuxiliaryTitle(aux);
            CloseAuxiliary();
            LiveAnnouncementText = Locale switch
            {
                "pl" => $"Zamknięto okno: {title}.",
                "de" => $"Dialog geschlossen: {title}.",
                _ => $"Closed dialog: {title}.",
            };
            return true;
        }

        if (IsFocusMode)
        {
            _ = SetFocusMode(false);
            FocusTargetAutomationId = "editor.body";
            return true;
        }

        return false;
    }

    public BrulionSettingsSectionSnapshot SelectSettingsSection(BrulionSettingsSectionId section)
    {
        ActiveSettingsSection = section;
        LastFailClosedNotice = "";
        BrulionSettingsSectionSnapshot snap = SettingsDomain.LoadSection(section);
        ActiveSectionJson = snap.Response.Json;
        ActiveSectionSummary = snap.DisplaySummary;
        ActiveSectionIsAndroidOnly = snap.IsAndroidOnly;
        if (snap.IsAndroidOnly)
        {
            SettingsEntries.Clear();
        }
        else
        {
            ReplaceCollection(SettingsEntries, BrulionJsonDecoders.DecodeSettingsEntries(snap.Response.Json));
            RecordFailClosedIfAny($"settings.{snap.Descriptor.Id}", snap.Response);
        }
        string title = GetSettingsSectionTitle(section);
        StatusMessage = snap.IsAndroidOnly
            ? Locale switch
            {
                "pl" => "Ustawienia Androida są dostępne tylko na Androidzie.",
                "de" => "Android-Einstellungen gelten nur unter Android.",
                _ => "Android settings are Android-only on Windows.",
            }
            : $"Settings: {title}";
        return snap;
    }

    public string CreateVault(string vaultPath)
    {
        string normalized = NormalizeVaultRootPath(vaultPath);
        string payload = $"{{\"path\":\"{EscapeJson(normalized)}\"}}";
        string json = _session.Rpc("vault.create", payload);
        ActiveVaultPath = normalized;
        RefreshState();
        StatusMessage = $"Vault created: {normalized}";
        return json;
    }

    public string OpenVault(string vaultPath)
    {
        string normalized = NormalizeVaultRootPath(vaultPath);
        string payload = $"{{\"path\":\"{EscapeJson(normalized)}\"}}";
        string json = _session.Rpc("vault.open", payload);
        ActiveVaultPath = normalized;
        RefreshState();
        StatusMessage = $"Vault opened: {normalized}";
        return json;
    }

    public string CreatePage(string pagePath, string content)
    {
        if (IsAppLocked)
        {
            throw new InvalidOperationException("Cannot create page while Brulion is locked.");
        }
        string normalized = NormalizeNotePath(pagePath);
        FlushDirtyEditorIfNeeded();

        string payload = $"{{\"path\":\"{EscapeJson(normalized)}\",\"content\":\"{EscapeJson(content)}\"}}";
        string json = _session.Rpc("page.create", payload);
        SetCleanEditorState(normalized, content);
        RefreshState();
        StatusMessage = $"Created {normalized}";
        LiveAnnouncementText = Locale switch
        {
            "pl" => $"Utworzono stronę {normalized}.",
            "de" => $"Seite erstellt: {normalized}.",
            _ => $"Created page {normalized}.",
        };
        return json;
    }

    public string ReadPage(string pageId)
    {
        if (IsAppLocked)
        {
            throw new InvalidOperationException("Cannot read page while Brulion is locked.");
        }
        string normalized = NormalizeNotePath(pageId);
        if (!string.Equals(normalized, ActivePageId, StringComparison.Ordinal))
        {
            FlushDirtyEditorIfNeeded();
        }

        string payload = $"{{\"pageId\":\"{EscapeJson(normalized)}\"}}";
        string json = _session.Rpc("page.read", payload);
        ApplyLoadedPageContent(normalized, json);
        StatusMessage = $"Loaded {normalized}";
        return json;
    }

    public string SaveActivePage()
    {
        if (IsAppLocked)
        {
            throw new InvalidOperationException("Cannot save active page while Brulion is locked.");
        }
        if (string.IsNullOrWhiteSpace(ActivePageId))
        {
            throw new InvalidOperationException("No active page selected.");
        }

        BrulionRpcResponse resp = SavePageOverride is not null
            ? SavePageOverride(ActivePageId, EditorContent)
            : _session.RpcRaw(
                "page.write",
                $"{{\"pageId\":\"{EscapeJson(ActivePageId)}\",\"content\":\"{EscapeJson(EditorContent)}\"}}");

        if (!resp.IsOk)
        {
            // Refuse silent data loss: keep dirty state, buffer text, and main window hold intact!
            SyncDirtyBufferState();
            LiveAnnouncementText = Locale switch
            {
                "pl" => $"Nie udało się zapisać strony {ActivePageId}. Niezapisane zmiany zostały zachowane.",
                "de" => $"Seite {ActivePageId} konnte nicht gespeichert werden. Ungespeicherte Änderungen bleiben erhalten.",
                _ => $"Could not save {ActivePageId}. Unsaved changes were kept in the editor.",
            };
            StatusMessage = LiveAnnouncementText;
            throw new BrulionFfiException(resp.Status, $"RPC 'page.write' failed: {resp.Json}", resp.Json);
        }

        _lastSavedEditorContent = _editorContent;
        SyncDirtyBufferState();
        RefreshState();
        StatusMessage = $"Saved {ActivePageId}";
        LiveAnnouncementText = Locale switch
        {
            "pl" => $"Zapisano {ActivePageId}.",
            "de" => $"Gespeichert: {ActivePageId}.",
            _ => $"Saved {ActivePageId}.",
        };
        return resp.Json;
    }

    /// <summary>
    /// Flushes dirty editor edits to the active page before destructive transitions (page switch,
    /// new note, rename/move, or active-note task append). Throws without clearing dirty state if
    /// persistence fails so unsaved work is never silently discarded.
    /// </summary>
    public void FlushDirtyEditorIfNeeded()
    {
        if (!IsEditorDirty || string.IsNullOrWhiteSpace(ActivePageId))
        {
            return;
        }
        _ = SaveActivePage();
    }

    /// <summary>
    /// Guards closing the main window or quitting the application when unsaved editor edits exist.
    /// </summary>
    public BrulionRpcResponse RequestQuitWithGuard(bool forceDiscard = false)
    {
        BrulionRpcResponse decision = TrayAndQuit.RequestWindowCloseWithDirtyGuard(
            "main",
            IsEditorDirty,
            ActivePageId,
            forceDiscard);
        if (BrulionTrayAndQuitCoordinator.IsCloseConfirmationRequired(decision))
        {
            LiveAnnouncementText = LocalizedString("unsaved.title");
            StatusMessage = LocalizedString("unsaved.quit_body");
        }
        else if (forceDiscard)
        {
            _mainWindowDirtyHold = false;
        }
        return decision;
    }

    public BrulionRpcResponse RenamePage(string pageId, string newPath)
    {
        if (IsAppLocked)
        {
            return AppLockedResponse("page.rename");
        }
        string normFrom = NormalizeNotePath(pageId);
        string normTo = NormalizeNotePath(newPath);
        if (string.Equals(normFrom, ActivePageId, StringComparison.Ordinal))
        {
            FlushDirtyEditorIfNeeded();
        }
        BrulionRpcResponse resp = Domain.RenamePage(normFrom, normTo);
        if (resp.IsOk)
        {
            if (string.Equals(normFrom, ActivePageId, StringComparison.Ordinal))
            {
                ActivePageId = normTo;
            }
            RefreshState();
            StatusMessage = $"Renamed {normFrom} -> {normTo}";
        }
        return resp;
    }

    public BrulionRpcResponse MovePage(string pageId, string targetFolder)
    {
        if (IsAppLocked)
        {
            return AppLockedResponse("page.move");
        }
        string normPage = NormalizeNotePath(pageId);
        string normFolder = NormalizeRelativeFolderPath(targetFolder);
        if (string.Equals(normPage, ActivePageId, StringComparison.Ordinal))
        {
            FlushDirtyEditorIfNeeded();
        }
        BrulionRpcResponse resp = Domain.MovePage(normPage, normFolder);
        if (resp.IsOk)
        {
            if (string.Equals(normPage, ActivePageId, StringComparison.Ordinal))
            {
                string fileName = normPage.Contains('/')
                    ? normPage[(normPage.LastIndexOf('/') + 1)..]
                    : normPage;
                ActivePageId = string.IsNullOrEmpty(normFolder) ? fileName : $"{normFolder}/{fileName}";
            }
            RefreshState();
            StatusMessage = $"Moved {normPage} -> {normFolder}";
        }
        return resp;
    }

    public BrulionRpcResponse TrashPage(string path)
    {
        if (IsAppLocked)
        {
            return AppLockedResponse("cleanup.trash");
        }
        string normalized = NormalizeNotePath(path);
        if (string.Equals(normalized, ActivePageId, StringComparison.Ordinal))
        {
            FlushDirtyEditorIfNeeded();
        }
        BrulionRpcResponse resp = Domain.TrashPage(normalized);
        if (resp.IsOk)
        {
            if (string.Equals(normalized, ActivePageId, StringComparison.Ordinal))
            {
                SetCleanEditorState("", "");
            }
            RefreshState();
            StatusMessage = $"Moved to trash: {normalized}";
        }
        return resp;
    }

    public BrulionRpcResponse ListTrash() => Domain.ListTrash();

    public BrulionRpcResponse RestoreTrash(string entryId)
    {
        if (IsAppLocked)
        {
            return AppLockedResponse("trash.restore");
        }
        BrulionRpcResponse resp = Domain.RestoreTrash(entryId);
        if (resp.IsOk)
        {
            RefreshState();
            StatusMessage = $"Restored trash entry {entryId}";
        }
        return resp;
    }

    public string OpenJournal(string isoDate)
    {
        if (IsAppLocked)
        {
            throw new InvalidOperationException("Cannot open journal while Brulion is locked.");
        }
        FlushDirtyEditorIfNeeded();
        ActiveDestinationKind = BrulionDestinationKind.Journal;
        SetField(ref _activeDestination, "journal", nameof(ActiveDestination));
        string payload = $"{{\"date\":\"{EscapeJson(isoDate)}\"}}";
        string json = _session.Rpc("journal.dayPage", payload);
        if (TryExtractJournalPage(json, out string? pageId, out string? content)
            && !string.IsNullOrWhiteSpace(pageId))
        {
            SetCleanEditorState(pageId, content ?? string.Empty);
        }
        RefreshState();
        StatusMessage = $"Opened journal {isoDate}";
        return json;
    }

    public string Search(string query)
    {
        if (IsAppLocked)
        {
            throw new InvalidOperationException("Cannot search while Brulion is locked.");
        }
        SearchQuery = query;
        string payload = $"{{\"query\":\"{EscapeJson(query)}\"}}";
        string json = _session.Rpc("search.query", payload);
        SearchResultsJson = json;
        ReplaceCollection(SearchHits, BrulionJsonDecoders.DecodeSearchHits(json));
        StatusMessage = $"Search completed for '{query}'";
        return json;
    }

    public string ToggleTask(string pageId, ulong lineIdx)
    {
        if (IsAppLocked)
        {
            throw new InvalidOperationException("Cannot toggle task while Brulion is locked.");
        }
        string normalized = NormalizeNotePath(pageId);
        if (string.Equals(normalized, ActivePageId, StringComparison.Ordinal))
        {
            FlushDirtyEditorIfNeeded();
        }
        string payload = $"{{\"pageId\":\"{EscapeJson(normalized)}\",\"lineIdx\":{lineIdx}}}";
        string json = _session.Rpc("tasks.toggle", payload);
        if (string.Equals(normalized, ActivePageId, StringComparison.Ordinal))
        {
            BrulionRpcResponse reload = _session.RpcRaw("page.read", $"{{\"pageId\":\"{EscapeJson(normalized)}\"}}");
            if (reload.IsOk)
            {
                ApplyLoadedPageContent(normalized, reload.Json);
            }
        }
        RefreshState();
        StatusMessage = $"Toggled task {normalized}:{lineIdx}";
        return json;
    }

    /// <summary>
    /// Adds a task to <paramref name="pageId"/> (or today's journal when null/empty).
    /// When targeting the active dirty page, flushes dirty edits first and reloads the combined
    /// content so neither unsaved text nor the new task is lost. When targeting another page
    /// (such as today's journal), preserves the active dirty buffer completely untouched.
    /// </summary>
    public BrulionRpcResponse AddTask(string text, string? pageId = null)
    {
        if (IsAppLocked)
        {
            return AppLockedResponse("tasks.add");
        }
        string? normalizedTarget = string.IsNullOrWhiteSpace(pageId)
            ? null
            : NormalizeNotePath(pageId);
        bool targetsActivePage = normalizedTarget is not null
            && string.Equals(normalizedTarget, ActivePageId, StringComparison.Ordinal);

        if (targetsActivePage && IsEditorDirty)
        {
            FlushDirtyEditorIfNeeded();
        }

        BrulionRpcResponse resp = Domain.AddTask(text, normalizedTarget);
        if (resp.IsOk)
        {
            if (targetsActivePage)
            {
                BrulionRpcResponse reload = _session.RpcRaw(
                    "page.read",
                    $"{{\"pageId\":\"{EscapeJson(normalizedTarget!)}\"}}");
                if (reload.IsOk)
                {
                    ApplyLoadedPageContent(normalizedTarget!, reload.Json);
                }
            }
            RefreshState();
            StatusMessage = "Added task";
        }
        return resp;
    }

    public BrulionRpcResponse ListTasks(bool includeDone = true) => Domain.OpenTasks(includeDone);

    public BrulionRpcResponse SaveTemplateFromPage(string sourcePath, string templateName)
    {
        string normalized = NormalizeNotePath(sourcePath);
        if (string.Equals(normalized, ActivePageId, StringComparison.Ordinal))
        {
            FlushDirtyEditorIfNeeded();
        }
        return Domain.SaveTemplateFromPage(normalized, templateName);
    }

    public BrulionRpcResponse ListTemplates() => Domain.ListTemplates();

    public BrulionRpcResponse CreatePageFromTemplate(string templatePath, string targetPath, string title)
    {
        FlushDirtyEditorIfNeeded();
        string normTemplate = NormalizeNotePath(templatePath);
        string normTarget = NormalizeNotePath(targetPath);
        BrulionRpcResponse resp = Domain.CreatePageFromTemplate(normTemplate, normTarget, title);
        if (resp.IsOk)
        {
            RefreshState();
        }
        return resp;
    }

    public BrulionRpcResponse InsertTemplate(string templatePath, string title) =>
        Domain.InsertTemplate(NormalizeNotePath(templatePath), title);

    public BrulionRpcResponse GetLocalSyncStatus(string targetDir) =>
        Domain.GetLocalSyncStatus(targetDir);

    public BrulionRpcResponse TriggerLocalSync(string targetDir) =>
        Domain.TriggerLocalSync(targetDir);

    // -------------------------------------------------------------------------
    // App Lock & Encrypted Notes (strictly audited Rust FFI or fail-closed)
    // Never echoes PIN/password text in any banner, status, or UIA announcement.
    // -------------------------------------------------------------------------

    public BrulionRpcResponse ConfigureAppLock(string newPassphrase, uint idleTimeoutMinutes = 5)
    {
        BrulionRpcResponse resp = CallCryptoRpc(
            "lock.configure",
            $"{{\"newPassphrase\":\"{EscapeJson(newPassphrase)}\",\"idleTimeoutMinutes\":{idleTimeoutMinutes}}}");
        if (resp.IsDelegatedToRustFfi)
        {
            RecordFailClosedIfAny("lock.configure", resp);
            AppLockAnnouncement = FormatFailClosedCryptoAnnouncement();
            AppLockErrorText = AppLockAnnouncement;
            return resp;
        }
        if (resp.IsOk)
        {
            AppLockErrorText = "";
            AppLockAnnouncement = Locale switch
            {
                "pl" => "Zapisano ustawienia blokady aplikacji.",
                "de" => "App-Sperre-Einstellungen gespeichert.",
                _ => "App lock settings saved.",
            };
            LiveAnnouncementText = AppLockAnnouncement;
            StatusMessage = AppLockAnnouncement;
        }
        else
        {
            AppLockErrorText = Locale switch
            {
                "pl" => "Nie udało się zapisać ustawień blokady aplikacji.",
                "de" => "App-Sperre-Einstellungen konnten nicht gespeichert werden.",
                _ => "Could not save app lock settings.",
            };
            AppLockAnnouncement = AppLockErrorText;
        }
        return resp;
    }

    public BrulionRpcResponse LockApp()
    {
        BrulionRpcResponse resp = CallCryptoRpc("lock.lock", "{}");
        if (resp.IsDelegatedToRustFfi)
        {
            RecordFailClosedIfAny("lock.lock", resp);
            AppLockAnnouncement = FormatFailClosedCryptoAnnouncement();
            AppLockErrorText = AppLockAnnouncement;
            return resp;
        }

        if (resp.IsOk && JsonContainsTrueProperty(resp.Json, "locked"))
        {
            _ = TrayAndQuit.LockApp();
            IsCommandPaletteOpen = false;
            ActiveAuxiliaryView = null;
            // Scrub all visible plaintext immediately so zero note data leaks while locked.
            SetCleanEditorState(ActivePageId, string.Empty);
            ActiveViewPayloadJson = "{}";
            SearchResultsJson = "[]";
            TreeJson = "{}";
            TasksJson = "[]";
            EventsJson = "[]";
            ScrubTypedDomainState();
            IsAppLocked = true;
            AppLockErrorText = "";
            FocusTargetAutomationId = "lock.pinInput";
            AppLockAnnouncement = LocalizedString("lock.app_locked_title");
            LiveAnnouncementText = AppLockAnnouncement;
            StatusMessage = AppLockAnnouncement;
        }
        return resp;
    }

    public BrulionRpcResponse UnlockApp(string passphrase)
    {
        BrulionRpcResponse resp = CallCryptoRpc(
            "lock.unlock",
            $"{{\"passphrase\":\"{EscapeJson(passphrase)}\"}}");
        if (resp.IsDelegatedToRustFfi)
        {
            RecordFailClosedIfAny("lock.unlock", resp);
            AppLockAnnouncement = FormatFailClosedCryptoAnnouncement();
            AppLockErrorText = AppLockAnnouncement;
            return resp;
        }

        if (resp.IsOk && JsonContainsTrueProperty(resp.Json, "unlocked"))
        {
            _ = TrayAndQuit.UnlockApp();
            IsAppLocked = false;
            AppLockErrorText = "";
            FocusTargetAutomationId = "editor.body";
            AppLockAnnouncement = Locale switch
            {
                "pl" => "Brulion został odblokowany.",
                "de" => "Brulion wurde entsperrt.",
                _ => "Brulion unlocked.",
            };
            LiveAnnouncementText = AppLockAnnouncement;
            StatusMessage = AppLockAnnouncement;
            if (!string.IsNullOrWhiteSpace(ActiveVaultPath))
            {
                RefreshState();
            }
        }
        else
        {
            // Never echo entered passphrase/PIN!
            AppLockErrorText = Locale switch
            {
                "pl" => "Nieprawidłowy PIN lub hasło. Spróbuj ponownie.",
                "de" => "Ungültige PIN oder falsches Passwort. Erneut versuchen.",
                _ => "Incorrect PIN or passphrase. Try again.",
            };
            AppLockAnnouncement = AppLockErrorText;
            FocusTargetAutomationId = "lock.pinInput";
        }
        return resp;
    }

    public BrulionRpcResponse EncryptNote(string pageId, string password, string hint = "")
    {
        string normalized = NormalizeNotePath(pageId);
        BrulionRpcResponse resp = CallCryptoRpc(
            "encryption.encryptNote",
            $"{{\"pageId\":\"{EscapeJson(normalized)}\",\"password\":\"{EscapeJson(password)}\",\"hint\":\"{EscapeJson(hint)}\"}}");
        if (resp.IsDelegatedToRustFfi)
        {
            RecordFailClosedIfAny("encryption.encryptNote", resp);
            LiveAnnouncementText = FormatFailClosedCryptoAnnouncement();
            return resp;
        }
        if (resp.IsOk)
        {
            LiveAnnouncementText = Locale switch
            {
                "pl" => "Notatka została zaszyfrowana (.mdenc).",
                "de" => "Notiz wurde verschlüsselt (.mdenc).",
                _ => "Note encrypted (.mdenc).",
            };
            StatusMessage = LiveAnnouncementText;
        }
        return resp;
    }

    public BrulionRpcResponse LockNote(string pageId)
    {
        string normalized = NormalizeNotePath(pageId);
        BrulionRpcResponse resp = CallCryptoRpc(
            "encryption.lockNote",
            $"{{\"pageId\":\"{EscapeJson(normalized)}\"}}");
        if (resp.IsDelegatedToRustFfi)
        {
            RecordFailClosedIfAny("encryption.lockNote", resp);
            LiveAnnouncementText = FormatFailClosedCryptoAnnouncement();
            return resp;
        }
        if (resp.IsOk)
        {
            if (string.Equals(normalized, ActivePageId, StringComparison.Ordinal))
            {
                SetCleanEditorState(normalized, string.Empty);
            }
            LiveAnnouncementText = LocalizedString("lock.note_encrypted_title");
            StatusMessage = LiveAnnouncementText;
        }
        return resp;
    }

    public BrulionRpcResponse UnlockNote(string pageId, string password)
    {
        string normalized = NormalizeNotePath(pageId);
        BrulionRpcResponse resp = CallCryptoRpc(
            "encryption.unlockNote",
            $"{{\"pageId\":\"{EscapeJson(normalized)}\",\"password\":\"{EscapeJson(password)}\"}}");
        if (resp.IsDelegatedToRustFfi)
        {
            RecordFailClosedIfAny("encryption.unlockNote", resp);
            LiveAnnouncementText = FormatFailClosedCryptoAnnouncement();
            return resp;
        }
        if (resp.IsOk && !JsonContainsFalseProperty(resp.Json, "ok"))
        {
            if (TryExtractPageContent(resp.Json, out string? unlockedBody, out bool isLockedEnc)
                && !isLockedEnc
                && unlockedBody is not null)
            {
                SetCleanEditorState(normalized, unlockedBody);
            }
            LiveAnnouncementText = Locale switch
            {
                "pl" => "Zaszyfrowana notatka została odblokowana.",
                "de" => "Verschlüsselte Notiz wurde entsperrt.",
                _ => "Encrypted note unlocked.",
            };
            StatusMessage = LiveAnnouncementText;
        }
        else
        {
            // Never echo password!
            LiveAnnouncementText = Locale switch
            {
                "pl" => "Nie udało się odblokować zaszyfrowanej notatki.",
                "de" => "Verschlüsselte Notiz konnte nicht entsperrt werden.",
                _ => "Could not unlock encrypted note.",
            };
            StatusMessage = LiveAnnouncementText;
        }
        return resp;
    }

    public BrulionRpcResponse DecryptNotePermanently(string pageId, string password)
    {
        string normalized = NormalizeNotePath(pageId);
        BrulionRpcResponse resp = CallCryptoRpc(
            "encryption.decryptNotePermanently",
            $"{{\"pageId\":\"{EscapeJson(normalized)}\",\"password\":\"{EscapeJson(password)}\"}}");
        if (resp.IsDelegatedToRustFfi)
        {
            RecordFailClosedIfAny("encryption.decryptNotePermanently", resp);
            LiveAnnouncementText = FormatFailClosedCryptoAnnouncement();
            return resp;
        }
        if (resp.IsOk)
        {
            LiveAnnouncementText = Locale switch
            {
                "pl" => "Notatka została trwale odszyfrowana.",
                "de" => "Notiz wurde dauerhaft entschlüsselt.",
                _ => "Note permanently decrypted.",
            };
            StatusMessage = LiveAnnouncementText;
        }
        return resp;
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
        ReplaceCollection(Events, BrulionJsonDecoders.DecodeEvents(ev));
        return ev;
    }

    public void RefreshState()
    {
        TreeJson = _session.Rpc("tree.list", "{}");
        TasksJson = _session.Rpc("tasks.list", "{\"includeDone\":true}");
        (IReadOnlyList<string> folders, IReadOnlyList<string> pages) = BrulionJsonDecoders.DecodeTreeRaw(TreeJson);
        _rawFolders = folders;
        _rawPages = pages;
        // Auto-expand only newly discovered folders so user collapse choices survive refreshes.
        foreach (string folder in folders)
        {
            if (_knownFolders.Add(folder))
            {
                _expandedFolders.Add(folder);
            }
        }
        foreach (string page in pages)
        {
            int slash = page.Replace('\\', '/').LastIndexOf('/');
            if (slash > 0)
            {
                string[] parts = page.Replace('\\', '/')[..slash].Split('/', StringSplitOptions.RemoveEmptyEntries);
                string cur = string.Empty;
                foreach (string part in parts)
                {
                    cur = string.IsNullOrEmpty(cur) ? part : $"{cur}/{part}";
                    if (_knownFolders.Add(cur))
                    {
                        _expandedFolders.Add(cur);
                    }
                }
            }
        }
        RebuildTreeItems();
        ReplaceCollection(Tasks, BrulionJsonDecoders.DecodeTasks(TasksJson));
        PersistenceRev = _session.PersistenceRev();
    }

    // -------------------------------------------------------------------------
    // Interactive domain actions backing dedicated WinUI 3 views
    // -------------------------------------------------------------------------

    public BrulionRpcResponse OpenNote(string pagePath)
    {
        if (IsAppLocked)
        {
            return AppLockedResponse("open_note");
        }
        return NavigateTo(BrulionDestinationKind.Page, pagePath);
    }

    public void ToggleFolderExpanded(string folderPath)
    {
        if (string.IsNullOrWhiteSpace(folderPath))
        {
            return;
        }
        string norm = folderPath.Trim().Replace('\\', '/').Trim('/');
        if (!_expandedFolders.Remove(norm))
        {
            _expandedFolders.Add(norm);
        }
        RebuildTreeItems();
    }

    public void SelectTag(string tag)
    {
        SelectedTag = tag ?? string.Empty;
        BrulionTagItemModel? match = Tags.FirstOrDefault(t => string.Equals(t.Tag, SelectedTag, StringComparison.OrdinalIgnoreCase));
        ReplaceCollection(TagMatchingPages, match?.PageIds ?? []);
    }

    public void RevealFlashcardAnswer()
    {
        if (CurrentFlashcard is not null)
        {
            IsFlashcardAnswerRevealed = true;
        }
    }

    public BrulionRpcResponse ReviewFlashcard(string cardId, string grade)
    {
        if (IsAppLocked)
        {
            return AppLockedResponse("flashcards.review");
        }
        BrulionRpcResponse resp = Domain.ReviewFlashcard(cardId, grade);
        if (resp.IsOk)
        {
            BrulionRpcResponse dueResp = Domain.OpenFlashcardsDue();
            ReplaceCollection(Flashcards, BrulionJsonDecoders.DecodeFlashcards(dueResp.Json));
            CurrentFlashcard = Flashcards.FirstOrDefault();
            IsFlashcardAnswerRevealed = false;
            StatusMessage = $"Reviewed card ({grade})";
            LiveAnnouncementText = Locale switch
            {
                "pl" => $"Oceniono fiszkę ({grade}).",
                "de" => $"Lernkarte bewertet ({grade}).",
                _ => $"Flashcard graded ({grade}).",
            };
        }
        return resp;
    }

    public BrulionRpcResponse CreateHabit(string name, string schedule = "daily")
    {
        if (IsAppLocked)
        {
            return AppLockedResponse("habits.create");
        }
        BrulionRpcResponse resp = Domain.CreateHabit(name, schedule);
        if (resp.IsOk)
        {
            BrulionRpcResponse sumResp = Domain.OpenHabitsSummary();
            ReplaceCollection(Habits, BrulionJsonDecoders.DecodeHabits(sumResp.Json));
            RefreshState();
            StatusMessage = $"Created habit: {name}";
            LiveAnnouncementText = Locale switch
            {
                "pl" => $"Dodano nawyk: {name}.",
                "de" => $"Gewohnheit erstellt: {name}.",
                _ => $"Created habit: {name}.",
            };
        }
        return resp;
    }

    public BrulionRpcResponse ToggleHabit(string name, string? isoDate = null)
    {
        if (IsAppLocked)
        {
            return AppLockedResponse("habits.toggle");
        }
        BrulionRpcResponse resp = Domain.ToggleHabit(name, isoDate);
        if (resp.IsOk)
        {
            BrulionRpcResponse sumResp = Domain.OpenHabitsSummary();
            ReplaceCollection(Habits, BrulionJsonDecoders.DecodeHabits(sumResp.Json));
            RefreshState();
            StatusMessage = $"Toggled habit: {name}";
        }
        return resp;
    }

    public BrulionRpcResponse LogGymSet(
        string exercise,
        double weightKg,
        ulong reps,
        ulong sets,
        string? isoDate = null)
    {
        if (IsAppLocked)
        {
            return AppLockedResponse("gym.logSet");
        }
        BrulionRpcResponse resp = Domain.LogGymSet(exercise, weightKg, reps, sets, isoDate);
        if (resp.IsOk)
        {
            BrulionRpcResponse sumResp = Domain.OpenGymSummary();
            GymSummary = BrulionJsonDecoders.DecodeGymSummary(sumResp.Json);
            RefreshState();
            StatusMessage = $"Logged {sets}×{reps} {exercise} ({weightKg:0.#} kg)";
        }
        return resp;
    }

    public BrulionRpcResponse LogGymWeight(double weightKg, string? isoDate = null)
    {
        if (IsAppLocked)
        {
            return AppLockedResponse("gym.logWeight");
        }
        BrulionRpcResponse resp = Domain.LogGymWeight(weightKg, isoDate);
        if (resp.IsOk)
        {
            BrulionRpcResponse sumResp = Domain.OpenGymSummary();
            GymSummary = BrulionJsonDecoders.DecodeGymSummary(sumResp.Json);
            RefreshState();
            StatusMessage = $"Logged weight {weightKg:0.#} kg";
        }
        return resp;
    }

    public BrulionRpcResponse SelectCanvas(string path)
    {
        if (IsAppLocked)
        {
            return AppLockedResponse("canvas.read");
        }
        BrulionRpcResponse resp = Domain.ReadCanvas(path);
        if (resp.IsOk)
        {
            SelectedCanvas = BrulionJsonDecoders.DecodeCanvasDoc(path, resp.Json);
            StatusMessage = $"Canvas: {path}";
        }
        return resp;
    }

    public BrulionRpcResponse SelectBase(string path, string viewName = "")
    {
        if (IsAppLocked)
        {
            return AppLockedResponse("bases.evaluate");
        }
        BrulionRpcResponse resp = Domain.EvaluateBase(path, viewName);
        if (resp.IsOk)
        {
            SelectedBaseResult = BrulionJsonDecoders.DecodeBaseResult(path, resp.Json);
            StatusMessage = $"Base: {path}";
        }
        return resp;
    }

    public BrulionRpcResponse ToggleExtension(string extId, bool enabled)
    {
        if (IsAppLocked)
        {
            return AppLockedResponse("extensions.toggle");
        }
        BrulionRpcResponse resp = Domain.ToggleExtension(extId, enabled);
        if (resp.IsOk)
        {
            BrulionRpcResponse listResp = Domain.OpenExtensionsList();
            ReplaceCollection(Extensions, BrulionJsonDecoders.DecodeExtensions(listResp.Json));
            StatusMessage = enabled ? $"Enabled extension {extId}" : $"Disabled extension {extId}";
        }
        return resp;
    }

    public BrulionRpcResponse ActivateContribution(string extId, string kind, string contribId)
    {
        if (IsAppLocked)
        {
            return AppLockedResponse("extensions.activateContribution");
        }
        BrulionRpcResponse resp = Domain.ActivateExtensionContribution(extId, kind, contribId);
        RecordFailClosedIfAny("extensions.activateContribution", resp);
        StatusMessage = resp.IsOk
            ? $"Activated {contribId}"
            : $"Contribution failed ({resp.ExtractErrorCode() ?? resp.Status.ToString()})";
        return resp;
    }

    public void SelectAgentThread(string threadId)
    {
        SelectedAgentThread = AgentThreads.FirstOrDefault(t => string.Equals(t.Id, threadId, StringComparison.Ordinal));
    }

    public BrulionRpcResponse RecordAgentTurn(string threadId, string content, string role = "user")
    {
        if (IsAppLocked)
        {
            return AppLockedResponse("agents.recordTurn");
        }
        BrulionRpcResponse resp = Domain.RecordAgentTurn(
            threadId,
            role,
            content,
            DateTime.UtcNow.ToString("yyyy-MM-ddTHH:mm:ssZ"));
        if (resp.IsOk)
        {
            BrulionRpcResponse listResp = Domain.OpenAgentsList();
            ReplaceCollection(AgentThreads, BrulionJsonDecoders.DecodeAgentThreads(listResp.Json));
            SelectedAgentThread = AgentThreads.FirstOrDefault(t => string.Equals(t.Id, threadId, StringComparison.Ordinal))
                ?? AgentThreads.FirstOrDefault();
            StatusMessage = $"Recorded turn in {threadId}";
        }
        return resp;
    }

    public BrulionRpcResponse InspectPdfDocument(string path)
    {
        if (IsAppLocked)
        {
            return AppLockedResponse("pdf_inspect");
        }
        BrulionRpcResponse resp = Domain.InspectPdf(path);
        PdfInfo = BrulionJsonDecoders.DecodePdfInfo(path, resp);
        RecordFailClosedIfAny("pdf_inspect", resp);
        return resp;
    }

    public BrulionRpcResponse CheckWebViewerUrl(string url)
    {
        if (IsAppLocked)
        {
            return AppLockedResponse("webpicture_download");
        }
        WebViewerUrl = url;
        BrulionRpcResponse resp = Domain.CheckWebPictureFetch(url);
        WebViewerStatus = BrulionJsonDecoders.DecodeWebViewerStatus(url, resp);
        RecordFailClosedIfAny("webpicture_download", resp);
        return resp;
    }

    public BrulionRpcResponse RefreshStartStatus()
    {
        BrulionRpcResponse engResp = Auxiliary.GetEngineStatus();
        BrulionRpcResponse bootResp = Auxiliary.GetBootstrapInfo();
        EngineStatus = BrulionJsonDecoders.DecodeEngineStatus(engResp.Json, bootResp.Json);
        return engResp;
    }

    public BrulionRpcResponse RefreshBackups()
    {
        if (IsAppLocked)
        {
            return AppLockedResponse("backups.list");
        }
        BrulionRpcResponse resp = Auxiliary.ListBackups();
        ReplaceCollection(Backups, BrulionJsonDecoders.DecodeBackups(resp.Json));
        return resp;
    }

    public BrulionRpcResponse CreateBackup()
    {
        if (IsAppLocked)
        {
            return AppLockedResponse("backups.create");
        }
        BrulionRpcResponse resp = Auxiliary.CreateBackup();
        if (resp.IsOk)
        {
            _ = RefreshBackups();
            StatusMessage = "Backup created";
            LiveAnnouncementText = Locale switch
            {
                "pl" => "Utworzono kopię zapasową.",
                "de" => "Sicherung erstellt.",
                _ => "Backup created.",
            };
        }
        return resp;
    }

    public BrulionRpcResponse RestoreBackup(string backupId)
    {
        if (IsAppLocked)
        {
            return AppLockedResponse("backups.restore");
        }
        BrulionRpcResponse resp = Auxiliary.RestoreBackup(backupId);
        if (resp.IsOk)
        {
            RefreshState();
            _ = RefreshBackups();
            StatusMessage = $"Restored backup {backupId}";
            LiveAnnouncementText = Locale switch
            {
                "pl" => $"Przywrócono kopię zapasową {backupId}.",
                "de" => $"Sicherung wiederhergestellt: {backupId}.",
                _ => $"Restored backup {backupId}.",
            };
        }
        return resp;
    }

    public BrulionRpcResponse RefreshDiagLogs()
    {
        BrulionRpcResponse resp = Auxiliary.GetLogs();
        ReplaceCollection(DiagLogs, BrulionJsonDecoders.DecodeDiagLogs(resp.Json));
        return resp;
    }

    public BrulionRpcResponse ClearDiagLogs()
    {
        BrulionRpcResponse resp = Auxiliary.ClearLogs();
        if (resp.IsOk)
        {
            DiagLogs.Clear();
            StatusMessage = "Diagnostic logs cleared";
        }
        return resp;
    }

    public BrulionRpcResponse AppendDiagLog(string level, string source, string message)
    {
        BrulionRpcResponse resp = Auxiliary.LogEvent(level, source, message);
        if (resp.IsOk)
        {
            _ = RefreshDiagLogs();
        }
        return resp;
    }

    public BrulionRpcResponse RunScanCornerDetection(string imagePath)
    {
        if (IsAppLocked)
        {
            return AppLockedResponse("docscan_detect_corners");
        }
        BrulionRpcResponse resp = Auxiliary.DetectScanCorners(imagePath);
        ScanStatusMessage = resp.IsOk
            ? "Document corners detected."
            : resp.ExtractErrorMessage() ?? "Document scanning requires an attached host image codec runtime.";
        RecordFailClosedIfAny("docscan_detect_corners", resp);
        return resp;
    }

    public BrulionRpcResponse ExportScanPdf(string outputPath)
    {
        if (IsAppLocked)
        {
            return AppLockedResponse("docscan_to_pdf");
        }
        BrulionRpcResponse resp = Auxiliary.ExportScanToPdf(outputPath);
        ScanStatusMessage = resp.IsOk
            ? $"Exported PDF: {outputPath}"
            : resp.ExtractErrorMessage() ?? "PDF export from scans requires an attached host codec runtime.";
        RecordFailClosedIfAny("docscan_to_pdf", resp);
        return resp;
    }

    private void RebuildTreeItems()
    {
        ReplaceCollection(TreeItems, BrulionJsonDecoders.BuildTreeItems(_rawFolders, _rawPages, _expandedFolders));
    }

    private void ApplyDestinationData(BrulionDestinationKind kind, string targetPage, BrulionRpcResponse resp)
    {
        switch (kind)
        {
            case BrulionDestinationKind.AllPages:
                ReplaceCollection(AllPages, BrulionJsonDecoders.DecodeAllPages(resp.Json));
                break;
            case BrulionDestinationKind.Search:
                ReplaceCollection(SearchHits, BrulionJsonDecoders.DecodeSearchHits(resp.Json));
                break;
            case BrulionDestinationKind.Tags:
                ReplaceCollection(Tags, BrulionJsonDecoders.DecodeTags(resp.Json));
                if (!string.IsNullOrEmpty(SelectedTag))
                {
                    SelectTag(SelectedTag);
                }
                else if (Tags.Count > 0)
                {
                    SelectTag(Tags[0].Tag);
                }
                else
                {
                    TagMatchingPages.Clear();
                }
                break;
            case BrulionDestinationKind.Calendar:
                ReplaceCollection(CalendarItems, BrulionJsonDecoders.DecodeCalendarItems(resp.Json));
                break;
            case BrulionDestinationKind.Tasks:
                ReplaceCollection(Tasks, BrulionJsonDecoders.DecodeTasks(resp.Json));
                break;
            case BrulionDestinationKind.Flashcards:
                ReplaceCollection(Flashcards, BrulionJsonDecoders.DecodeFlashcards(resp.Json));
                CurrentFlashcard = Flashcards.FirstOrDefault();
                IsFlashcardAnswerRevealed = false;
                break;
            case BrulionDestinationKind.Habits:
                ReplaceCollection(Habits, BrulionJsonDecoders.DecodeHabits(resp.Json));
                break;
            case BrulionDestinationKind.Gym:
                GymSummary = BrulionJsonDecoders.DecodeGymSummary(resp.Json);
                break;
            case BrulionDestinationKind.Canvas:
                ReplaceCollection(Canvases, BrulionJsonDecoders.DecodeCanvasList(resp.Json));
                if (Canvases.Count > 0)
                {
                    BrulionRpcResponse readResp = Domain.ReadCanvas(Canvases[0].Path);
                    SelectedCanvas = readResp.IsOk
                        ? BrulionJsonDecoders.DecodeCanvasDoc(Canvases[0].Path, readResp.Json)
                        : null;
                }
                else
                {
                    SelectedCanvas = null;
                }
                break;
            case BrulionDestinationKind.Bases:
                ReplaceCollection(Bases, BrulionJsonDecoders.DecodeBasesList(resp.Json));
                if (Bases.Count > 0)
                {
                    BrulionRpcResponse evalResp = Domain.EvaluateBase(Bases[0].Path);
                    SelectedBaseResult = evalResp.IsOk
                        ? BrulionJsonDecoders.DecodeBaseResult(Bases[0].Path, evalResp.Json)
                        : null;
                }
                else
                {
                    SelectedBaseResult = null;
                }
                break;
            case BrulionDestinationKind.Graph:
                GraphData = BrulionJsonDecoders.DecodeGraphData(resp.Json);
                break;
            case BrulionDestinationKind.Attachments:
                ReplaceCollection(Attachments, BrulionJsonDecoders.DecodeAttachments(resp.Json));
                break;
            case BrulionDestinationKind.Agents:
                ReplaceCollection(AgentThreads, BrulionJsonDecoders.DecodeAgentThreads(resp.Json));
                SelectedAgentThread = AgentThreads.FirstOrDefault();
                break;
            case BrulionDestinationKind.Projects:
                ReplaceCollection(Projects, BrulionJsonDecoders.DecodeProjects(resp.Json));
                break;
            case BrulionDestinationKind.Extensions:
                ReplaceCollection(Extensions, BrulionJsonDecoders.DecodeExtensions(resp.Json));
                break;
            case BrulionDestinationKind.Extension:
                ReplaceCollection(ExtensionContributions, BrulionJsonDecoders.DecodeExtensionContributions(resp.Json));
                break;
            case BrulionDestinationKind.Pdf:
                PdfInfo = BrulionJsonDecoders.DecodePdfInfo(
                    string.IsNullOrWhiteSpace(targetPage) ? "document.pdf" : targetPage,
                    resp);
                break;
            case BrulionDestinationKind.WebViewer:
                WebViewerStatus = BrulionJsonDecoders.DecodeWebViewerStatus(WebViewerUrl, resp);
                break;
            default:
                break;
        }
    }

    private void ApplyAuxiliaryData(BrulionAuxiliaryView view, BrulionRpcResponse resp)
    {
        switch (view)
        {
            case BrulionAuxiliaryView.StartView:
                BrulionRpcResponse bootResp = Auxiliary.GetBootstrapInfo();
                EngineStatus = BrulionJsonDecoders.DecodeEngineStatus(resp.Json, bootResp.Json);
                break;
            case BrulionAuxiliaryView.BackupsView:
                ReplaceCollection(Backups, BrulionJsonDecoders.DecodeBackups(resp.Json));
                break;
            case BrulionAuxiliaryView.LogsView:
                ReplaceCollection(DiagLogs, BrulionJsonDecoders.DecodeDiagLogs(resp.Json));
                break;
            case BrulionAuxiliaryView.ScanView:
                ScanStatusMessage = resp.IsOk
                    ? "Document scan ready."
                    : resp.ExtractErrorMessage() ?? "Document scanning requires an attached host image codec runtime.";
                break;
            default:
                break;
        }
    }

    private void ScrubTypedDomainState()
    {
        _knownFolders.Clear();
        _expandedFolders.Clear();
        _rawFolders = [];
        _rawPages = [];
        TreeItems.Clear();
        AllPages.Clear();
        SearchHits.Clear();
        Tags.Clear();
        TagMatchingPages.Clear();
        SelectedTag = "";
        CalendarItems.Clear();
        Tasks.Clear();
        Flashcards.Clear();
        CurrentFlashcard = null;
        IsFlashcardAnswerRevealed = false;
        Habits.Clear();
        GymSummary = new(0, 0, null, string.Empty, null, [], []);
        Canvases.Clear();
        SelectedCanvas = null;
        Bases.Clear();
        SelectedBaseResult = null;
        GraphData = new([], []);
        Attachments.Clear();
        AgentThreads.Clear();
        SelectedAgentThread = null;
        Projects.Clear();
        Extensions.Clear();
        ExtensionContributions.Clear();
        PdfInfo = null;
        WebViewerStatus = null;
        Backups.Clear();
        DiagLogs.Clear();
        SettingsEntries.Clear();
        Events.Clear();
        EngineStatus = null;
        ScanStatusMessage = "";
    }

    private static void ReplaceCollection<T>(ObservableCollection<T> target, IEnumerable<T> items)
    {
        target.Clear();
        foreach (T item in items)
        {
            target.Add(item);
        }
    }

    /// <summary>
    /// Normalizes a Windows or POSIX root directory path for the Blood C11 ABI (<c>\</c> -&gt; <c>/</c>).
    /// </summary>
    public static string NormalizeVaultRootPath(string path)
    {
        if (string.IsNullOrWhiteSpace(path))
        {
            throw new ArgumentException("Vault path must be non-empty.", nameof(path));
        }
        if (path.IndexOf('\0') >= 0)
        {
            throw new ArgumentException("Vault path must not contain null bytes.", nameof(path));
        }
        return path.Trim().Replace('\\', '/');
    }

    /// <summary>
    /// Normalizes a relative vault note path (<c>\</c> -&gt; <c>/</c>), preserving vault jail invariants
    /// by rejecting <c>..</c> traversal segments and null bytes.
    /// </summary>
    public static string NormalizeNotePath(string path)
    {
        if (string.IsNullOrWhiteSpace(path))
        {
            throw new ArgumentException("Note path must be non-empty.", nameof(path));
        }
        if (path.IndexOf('\0') >= 0)
        {
            throw new ArgumentException("Note path must not contain null bytes.", nameof(path));
        }
        string replaced = path.Trim().Replace('\\', '/');
        while (replaced.StartsWith("./", StringComparison.Ordinal))
        {
            replaced = replaced[2..];
        }
        replaced = replaced.TrimStart('/');
        string[] segments = replaced.Split('/', StringSplitOptions.RemoveEmptyEntries);
        if (segments.Length == 0)
        {
            throw new ArgumentException("Note path must resolve to a non-empty relative path.", nameof(path));
        }
        foreach (string seg in segments)
        {
            if (seg == ".." || seg == ".")
            {
                throw new ArgumentException($"Note path '{path}' contains forbidden traversal segment '{seg}'.", nameof(path));
            }
        }
        return string.Join('/', segments);
    }

    private static string NormalizeRelativeFolderPath(string folder)
    {
        if (string.IsNullOrWhiteSpace(folder))
        {
            return string.Empty;
        }
        return NormalizeNotePath(folder);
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

    private void SetCleanEditorState(string pageId, string content)
    {
        ActivePageId = pageId;
        _lastSavedEditorContent = content;
        SetField(ref _editorContent, content, nameof(EditorContent));
        SyncDirtyBufferState();
    }

    private void ApplyLoadedPageContent(string pageId, string readJson)
    {
        if (TryExtractPageContent(readJson, out string? content, out bool isLockedEncrypted))
        {
            SetCleanEditorState(pageId, isLockedEncrypted ? string.Empty : (content ?? string.Empty));
        }
        else
        {
            ActivePageId = pageId;
        }
    }

    private void SyncDirtyBufferState()
    {
        bool dirty = !string.IsNullOrWhiteSpace(ActivePageId)
            && !string.Equals(_editorContent, _lastSavedEditorContent, StringComparison.Ordinal);
        IsEditorDirty = dirty;

        if (_disposed)
        {
            return;
        }

        if (dirty && !_mainWindowDirtyHold)
        {
            _ = TrayAndQuit.HoldWindow("main", "unsaved", ActivePageId);
            _mainWindowDirtyHold = true;
        }
        else if (!dirty && _mainWindowDirtyHold)
        {
            _ = TrayAndQuit.ReleaseWindow("main");
            _mainWindowDirtyHold = false;
        }
    }

    private static bool TryExtractPageContent(string json, out string? content, out bool isLockedEncrypted)
    {
        content = null;
        isLockedEncrypted = false;
        if (string.IsNullOrWhiteSpace(json))
        {
            return false;
        }
        try
        {
            using JsonDocument doc = JsonDocument.Parse(json);
            JsonElement root = doc.RootElement;
            if (root.ValueKind != JsonValueKind.Object)
            {
                return false;
            }
            if (root.TryGetProperty("page", out JsonElement pageObj) && pageObj.ValueKind == JsonValueKind.Object)
            {
                root = pageObj;
            }
            bool encrypted = root.TryGetProperty("encrypted", out JsonElement encEl) && encEl.ValueKind == JsonValueKind.True;
            bool unlocked = root.TryGetProperty("unlocked", out JsonElement unlEl) && unlEl.ValueKind == JsonValueKind.True;
            if (encrypted && !unlocked)
            {
                isLockedEncrypted = true;
                content = string.Empty;
                return true;
            }
            if (root.TryGetProperty("content", out JsonElement contentEl) && contentEl.ValueKind == JsonValueKind.String)
            {
                content = contentEl.GetString() ?? string.Empty;
                return true;
            }
            if (root.TryGetProperty("body", out JsonElement bodyEl) && bodyEl.ValueKind == JsonValueKind.String)
            {
                content = bodyEl.GetString() ?? string.Empty;
                return true;
            }
        }
        catch (JsonException)
        {
            return false;
        }
        return false;
    }

    private static bool TryExtractJournalPage(string json, out string? pageId, out string? content)
    {
        pageId = null;
        content = null;
        if (string.IsNullOrWhiteSpace(json))
        {
            return false;
        }
        try
        {
            using JsonDocument doc = JsonDocument.Parse(json);
            JsonElement root = doc.RootElement;
            if (root.ValueKind != JsonValueKind.Object)
            {
                return false;
            }
            if (root.TryGetProperty("page", out JsonElement pageObj) && pageObj.ValueKind == JsonValueKind.Object)
            {
                root = pageObj;
            }
            if (root.TryGetProperty("id", out JsonElement idEl) && idEl.ValueKind == JsonValueKind.String)
            {
                pageId = idEl.GetString();
            }
            else if (root.TryGetProperty("path", out JsonElement pathEl) && pathEl.ValueKind == JsonValueKind.String)
            {
                pageId = pathEl.GetString();
            }
            if (root.TryGetProperty("content", out JsonElement contentEl) && contentEl.ValueKind == JsonValueKind.String)
            {
                content = contentEl.GetString();
            }
            return !string.IsNullOrWhiteSpace(pageId);
        }
        catch (JsonException)
        {
            return false;
        }
    }

    private static bool JsonContainsTrueProperty(string json, string propertyName)
    {
        if (string.IsNullOrWhiteSpace(json))
        {
            return false;
        }
        try
        {
            using JsonDocument doc = JsonDocument.Parse(json);
            return doc.RootElement.ValueKind == JsonValueKind.Object
                && doc.RootElement.TryGetProperty(propertyName, out JsonElement prop)
                && prop.ValueKind == JsonValueKind.True;
        }
        catch (JsonException)
        {
            return false;
        }
    }

    private static bool JsonContainsFalseProperty(string json, string propertyName)
    {
        if (string.IsNullOrWhiteSpace(json))
        {
            return false;
        }
        try
        {
            using JsonDocument doc = JsonDocument.Parse(json);
            return doc.RootElement.ValueKind == JsonValueKind.Object
                && doc.RootElement.TryGetProperty(propertyName, out JsonElement prop)
                && prop.ValueKind == JsonValueKind.False;
        }
        catch (JsonException)
        {
            return false;
        }
    }

    private BrulionRpcResponse AppLockedResponse(string action) =>
        new(
            BrulionStatus.RpcError,
            $"{{\"code\":\"app_locked\",\"error_code\":\"app_locked\",\"message\":\"Action '{EscapeJson(action)}' is blocked while Brulion is locked.\"}}");

    private string FormatLocalizedThemeAnnouncement() => Locale switch
    {
        "pl" => $"Motyw: {ThemeName}",
        "de" => $"Design: {ThemeName}",
        _ => $"Theme: {ThemeName}",
    };

    private string FormatFailClosedCryptoAnnouncement() => Locale switch
    {
        "pl" => "Wymagany zweryfikowany moduł Rust FFI (delegate_rust_ffi).",
        "de" => "Geprüftes Rust-FFI erforderlich (delegate_rust_ffi).",
        _ => "Audited Rust FFI is required (delegate_rust_ffi).",
    };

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
