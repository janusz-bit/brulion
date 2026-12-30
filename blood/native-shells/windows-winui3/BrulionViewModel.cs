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

    // Wave 1: Interactive Block Outliner & Inline Markdown
    private readonly HashSet<string> _collapsedBlockIds = new(StringComparer.Ordinal);
    private bool _isOutlinerMode;
    private int _selectedBlockIndex = -1;
    private string _selectedBlockEditText = "";

    // Wave 1: Editable Bases Table
    private List<BrulionBaseEditableRowModel> _allBaseRows = [];
    private readonly List<BrulionBaseEditableRowModel> _pendingDeletedBaseRows = [];
    private string _baseFilterQuery = "";
    private string _baseSortColumnId = "";
    private bool _baseSortDescending;
    private int _selectedBaseRowIndex = -1;
    private string _selectedBaseColumnId = "";
    private string _baseCellEditValue = "";
    private string _baseNewRowTitle = "";
    private string _baseStatusMessage = "";
    private string _baseErrorMessage = "";
    private bool _isBaseDirty;

    // Wave 1: Host-wired PDF Page Rendering
    private int _pdfCurrentPage = 1;
    private int _pdfDpi = 150;
    private BrulionPdfRenderedPageModel? _pdfRenderedPage;
    private string _pdfRenderStatusMessage = "";
    private bool _pdfRenderHasError;
    private string _pdfRenderErrorCode = "";

    // Wave 2: Interactive Canvas & Graph Viewport
    private string _selectedCanvasNodeId = "";
    private bool _isCanvasDirty;
    private string _canvasStatusMessage = "";
    private string _canvasErrorMessage = "";
    private string _selectedGraphNodeId = "";
    private int _canvasNextNodeSeq = 1;

    // Wave 2: Declarative Extension ViewTree Renderer
    private string _activeExtensionViewExtId = "";
    private string _activeExtensionViewId = "";
    private string _extensionViewTitle = "";
    private string _extensionViewStatusMessage = "";
    private string _extensionViewErrorMessage = "";
    private readonly Dictionary<string, string> _extensionViewInputs = new(StringComparer.Ordinal);
    private readonly Dictionary<string, bool> _extensionViewToggles = new(StringComparer.Ordinal);

    // Wave 2: Code Mode Git-Diff Viewer & Host-Wired PTY Panel
    private BrulionDiffFile? _selectedCodeDiffFile;
    private string _codeDiffStatusMessage = "";
    private string _codeDiffErrorMessage = "";
    private string _ptySessionId = "";
    private BrulionPtySessionState _ptyState = BrulionPtySessionState.Closed;
    private int _ptyCols = 80;
    private int _ptyRows = 24;
    private string _ptyInputText = "";
    private string _ptyStatusMessage = "";
    private string _ptyErrorMessage = "";
    private bool _ptyHasError;
    private ulong _ptyNextSeq = 1;
    private const int MaxPtyOutputLines = 500;

    public BrulionViewportState CanvasViewport { get; } = new();
    public BrulionViewportState GraphViewport { get; } = new();
    public BrulionDrawingDocument DrawingBoard { get; } = new();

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
    public ObservableCollection<BrulionCanvasNodeModel> CanvasNodes { get; } = [];
    public ObservableCollection<BrulionCanvasEdgeModel> CanvasEdges { get; } = [];
    public ObservableCollection<BrulionGraphLayoutNode> GraphLayoutNodes { get; } = [];
    public ObservableCollection<BrulionBaseSummaryModel> Bases { get; } = [];
    public ObservableCollection<BrulionBaseColumnModel> BaseColumns { get; } = [];
    public ObservableCollection<BrulionBaseEditableRowModel> BaseEditableRows { get; } = [];
    public ObservableCollection<BrulionAttachmentModel> Attachments { get; } = [];
    public ObservableCollection<BrulionAgentThreadModel> AgentThreads { get; } = [];
    public ObservableCollection<BrulionProjectModel> Projects { get; } = [];
    public ObservableCollection<BrulionExtensionModel> Extensions { get; } = [];
    public ObservableCollection<BrulionExtensionContributionModel> ExtensionContributions { get; } = [];
    public ObservableCollection<BrulionViewTreeNode> ExtensionViewNodes { get; } = [];
    public ObservableCollection<BrulionDiffFile> CodeDiffFiles { get; } = [];
    public ObservableCollection<BrulionDiffLine> CodeDiffLines { get; } = [];
    public ObservableCollection<BrulionPtyLine> PtyOutputLines { get; } = [];
    public ObservableCollection<BrulionBackupItemModel> Backups { get; } = [];
    public ObservableCollection<BrulionDiagLogModel> DiagLogs { get; } = [];
    public ObservableCollection<BrulionSettingsEntryModel> SettingsEntries { get; } = [];
    public ObservableCollection<BrulionEventEntryModel> Events { get; } = [];
    public ObservableCollection<BrulionBlockNode> OutlineBlocks { get; } = [];
    public ObservableCollection<BrulionBlockNode> VisibleOutlineBlocks { get; } = [];
    public ObservableCollection<BrulionInlineSpan> NoteClickableSpans { get; } = [];

    /// <summary>Optional test-only hook to simulate transient save errors without faking production handlers.</summary>
    internal Func<string, string, BrulionRpcResponse>? SavePageOverride { get; set; }

    /// <summary>Optional test-only hook to simulate backend bases.save rejections without weakening production code.</summary>
    internal Func<string, string, BrulionRpcResponse>? SaveBaseOverride { get; set; }

    /// <summary>Optional test-only hook to simulate backend bases.saveCells rejections.</summary>
    internal Func<string, string, string, BrulionRpcResponse>? SaveBaseCellOverride { get; set; }

    /// <summary>Optional test-only hook to simulate backend canvas.save rejections.</summary>
    internal Func<string, string, BrulionRpcResponse>? SaveCanvasOverride { get; set; }

    /// <summary>Optional test-only hook to exercise host-effect response decoding without a platform PDF/PTY binary.</summary>
    internal Func<string, string, BrulionRpcResponse>? HostEffectOverride { get; set; }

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
                RebuildOutlineBlocks();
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

    // Wave 1: Outliner properties
    public bool IsOutlinerMode
    {
        get => _isOutlinerMode;
        private set
        {
            if (SetField(ref _isOutlinerMode, value))
            {
                OnPropertyChanged(nameof(EditorModeLabel));
            }
        }
    }

    public string EditorModeLabel => Locale switch
    {
        "pl" => IsOutlinerMode ? "Konspekt" : "Źródło",
        "de" => IsOutlinerMode ? "Gliederung" : "Quelle",
        _ => IsOutlinerMode ? "Outliner" : "Source",
    };

    public int SelectedBlockIndex
    {
        get => _selectedBlockIndex;
        private set => SetField(ref _selectedBlockIndex, value);
    }

    public string SelectedBlockEditText
    {
        get => _selectedBlockEditText;
        set => SetField(ref _selectedBlockEditText, value ?? string.Empty);
    }

    // Wave 1: Editable Bases properties
    public string BaseFilterQuery
    {
        get => _baseFilterQuery;
        set
        {
            if (SetField(ref _baseFilterQuery, value ?? string.Empty))
            {
                RebuildVisibleBaseRows();
            }
        }
    }

    public string BaseSortColumnId
    {
        get => _baseSortColumnId;
        private set => SetField(ref _baseSortColumnId, value);
    }

    public bool BaseSortDescending
    {
        get => _baseSortDescending;
        private set => SetField(ref _baseSortDescending, value);
    }

    public int SelectedBaseRowIndex
    {
        get => _selectedBaseRowIndex;
        private set => SetField(ref _selectedBaseRowIndex, value);
    }

    public string SelectedBaseColumnId
    {
        get => _selectedBaseColumnId;
        set => SetField(ref _selectedBaseColumnId, value ?? string.Empty);
    }

    public string BaseCellEditValue
    {
        get => _baseCellEditValue;
        set => SetField(ref _baseCellEditValue, value ?? string.Empty);
    }

    public string BaseNewRowTitle
    {
        get => _baseNewRowTitle;
        set => SetField(ref _baseNewRowTitle, value ?? string.Empty);
    }

    public string BaseStatusMessage
    {
        get => _baseStatusMessage;
        private set => SetField(ref _baseStatusMessage, value);
    }

    public string BaseErrorMessage
    {
        get => _baseErrorMessage;
        private set => SetField(ref _baseErrorMessage, value);
    }

    public bool IsBaseDirty
    {
        get => _isBaseDirty;
        private set => SetField(ref _isBaseDirty, value);
    }

    // Wave 1: Host-wired PDF render properties
    public int PdfCurrentPage
    {
        get => _pdfCurrentPage;
        private set
        {
            if (SetField(ref _pdfCurrentPage, value))
            {
                OnPropertyChanged(nameof(PdfPageLabel));
            }
        }
    }

    public int PdfDpi
    {
        get => _pdfDpi;
        private set
        {
            if (SetField(ref _pdfDpi, value))
            {
                OnPropertyChanged(nameof(PdfZoomLabel));
            }
        }
    }

    public BrulionPdfRenderedPageModel? PdfRenderedPage
    {
        get => _pdfRenderedPage;
        private set => SetField(ref _pdfRenderedPage, value);
    }

    public string PdfRenderStatusMessage
    {
        get => _pdfRenderStatusMessage;
        private set => SetField(ref _pdfRenderStatusMessage, value);
    }

    public bool PdfRenderHasError
    {
        get => _pdfRenderHasError;
        private set => SetField(ref _pdfRenderHasError, value);
    }

    public string PdfRenderErrorCode
    {
        get => _pdfRenderErrorCode;
        private set => SetField(ref _pdfRenderErrorCode, value);
    }

    public string PdfZoomLabel => $"{(int)Math.Round(PdfDpi / 1.5)}%";

    public string PdfPageLabel => PdfInfo is { PageCount: > 0 } info
        ? $"{PdfCurrentPage} / {info.PageCount}"
        : $"{PdfCurrentPage}";

    // Wave 2: Canvas & Graph Viewport properties
    public string CanvasZoomLabel => CanvasViewport.ZoomLabel;
    public string CanvasPanLabel => CanvasViewport.PanLabel;
    public string SelectedCanvasNodeId
    {
        get => _selectedCanvasNodeId;
        private set
        {
            if (SetField(ref _selectedCanvasNodeId, value))
            {
                OnPropertyChanged(nameof(SelectedCanvasNode));
            }
        }
    }
    public BrulionCanvasNodeModel? SelectedCanvasNode =>
        SelectedCanvas?.Nodes.FirstOrDefault(n => string.Equals(n.Id, _selectedCanvasNodeId, StringComparison.Ordinal));
    public bool IsCanvasDirty
    {
        get => _isCanvasDirty;
        private set => SetField(ref _isCanvasDirty, value);
    }
    public string CanvasStatusMessage
    {
        get => _canvasStatusMessage;
        private set => SetField(ref _canvasStatusMessage, value);
    }
    public string CanvasErrorMessage
    {
        get => _canvasErrorMessage;
        private set => SetField(ref _canvasErrorMessage, value);
    }
    public string GraphZoomLabel => GraphViewport.ZoomLabel;
    public string GraphPanLabel => GraphViewport.PanLabel;
    public string SelectedGraphNodeId
    {
        get => _selectedGraphNodeId;
        private set => SetField(ref _selectedGraphNodeId, value);
    }

    // Wave 2: Extension ViewTree properties
    public string ActiveExtensionViewExtId
    {
        get => _activeExtensionViewExtId;
        private set => SetField(ref _activeExtensionViewExtId, value);
    }
    public string ActiveExtensionViewId
    {
        get => _activeExtensionViewId;
        private set => SetField(ref _activeExtensionViewId, value);
    }
    public string ExtensionViewTitle
    {
        get => _extensionViewTitle;
        private set => SetField(ref _extensionViewTitle, value);
    }
    public string ExtensionViewStatusMessage
    {
        get => _extensionViewStatusMessage;
        private set => SetField(ref _extensionViewStatusMessage, value);
    }
    public string ExtensionViewErrorMessage
    {
        get => _extensionViewErrorMessage;
        private set => SetField(ref _extensionViewErrorMessage, value);
    }
    public IReadOnlyDictionary<string, string> ExtensionViewInputs => _extensionViewInputs;
    public IReadOnlyDictionary<string, bool> ExtensionViewToggles => _extensionViewToggles;

    // Wave 2: Code Mode Git-Diff & PTY properties
    public BrulionDiffFile? SelectedCodeDiffFile
    {
        get => _selectedCodeDiffFile;
        private set => SetField(ref _selectedCodeDiffFile, value);
    }
    public string CodeDiffStatusMessage
    {
        get => _codeDiffStatusMessage;
        private set => SetField(ref _codeDiffStatusMessage, value);
    }
    public string CodeDiffErrorMessage
    {
        get => _codeDiffErrorMessage;
        private set => SetField(ref _codeDiffErrorMessage, value);
    }
    public string PtySessionId
    {
        get => _ptySessionId;
        private set
        {
            if (SetField(ref _ptySessionId, value))
            {
                OnPropertyChanged(nameof(PtyIsOpen));
            }
        }
    }
    public BrulionPtySessionState PtyState
    {
        get => _ptyState;
        private set
        {
            if (SetField(ref _ptyState, value))
            {
                OnPropertyChanged(nameof(PtyIsOpen));
            }
        }
    }
    public bool PtyIsOpen => PtyState == BrulionPtySessionState.Open && !string.IsNullOrEmpty(PtySessionId);
    public int PtyCols
    {
        get => _ptyCols;
        private set => SetField(ref _ptyCols, value);
    }
    public int PtyRows
    {
        get => _ptyRows;
        private set => SetField(ref _ptyRows, value);
    }
    public string PtyInputText
    {
        get => _ptyInputText;
        set => SetField(ref _ptyInputText, value ?? string.Empty);
    }
    public string PtyStatusMessage
    {
        get => _ptyStatusMessage;
        private set
        {
            if (SetField(ref _ptyStatusMessage, value))
            {
                OnPropertyChanged(nameof(PtyBannerMessage));
            }
        }
    }
    public string PtyErrorMessage
    {
        get => _ptyErrorMessage;
        private set
        {
            if (SetField(ref _ptyErrorMessage, value))
            {
                OnPropertyChanged(nameof(PtyBannerMessage));
            }
        }
    }
    public bool PtyHasError
    {
        get => _ptyHasError;
        private set
        {
            if (SetField(ref _ptyHasError, value))
            {
                OnPropertyChanged(nameof(PtyBannerMessage));
            }
        }
    }
    public string PtyBannerMessage => PtyHasError ? PtyErrorMessage : PtyStatusMessage;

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
            OnPropertyChanged(nameof(EditorModeLabel));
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
        BrulionRpcResponse resp = HostEffectOverride is not null
            ? HostEffectOverride(trimmed, payloadJson)
            : HybridRouter is not null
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
            ApplyLoadedCanvasDoc(BrulionJsonDecoders.DecodeCanvasDoc(path, resp.Json));
            StatusMessage = $"Canvas: {path}";
        }
        else
        {
            CanvasErrorMessage = resp.ExtractErrorMessage() ?? $"Failed to load canvas '{path}'.";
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
            LoadEditableBaseFromJson(resp.Json);
            StatusMessage = $"Base: {path}";
        }
        else
        {
            BaseErrorMessage = resp.ExtractErrorMessage() ?? $"Failed to load base '{path}'.";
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

    // ── Wave 2: Interactive Canvas & Graph ───────────────────────────────────

    public void CanvasPanBy(double dx, double dy)
    {
        if (IsAppLocked) return;
        CanvasViewport.PanBy(dx, dy);
        OnPropertyChanged(nameof(CanvasPanLabel));
    }

    public void CanvasZoomBy(double delta)
    {
        if (IsAppLocked) return;
        CanvasViewport.ZoomBy(delta);
        OnPropertyChanged(nameof(CanvasZoomLabel));
    }

    public void CanvasSetZoom(double zoom)
    {
        if (IsAppLocked) return;
        CanvasViewport.SetZoom(zoom);
        OnPropertyChanged(nameof(CanvasZoomLabel));
    }

    public void CanvasResetViewport()
    {
        if (IsAppLocked) return;
        CanvasViewport.Reset();
        OnPropertyChanged(nameof(CanvasZoomLabel));
        OnPropertyChanged(nameof(CanvasPanLabel));
    }

    public void SelectCanvasNode(string? nodeId)
    {
        if (IsAppLocked) return;
        if (string.IsNullOrWhiteSpace(nodeId) || SelectedCanvas is null)
        {
            SelectedCanvasNodeId = string.Empty;
            return;
        }
        SelectedCanvasNodeId = SelectedCanvas.Nodes.Any(n => string.Equals(n.Id, nodeId, StringComparison.Ordinal))
            ? nodeId
            : string.Empty;
    }

    public BrulionCanvasNodeModel? HitTestAndSelectCanvasNode(double screenX, double screenY)
    {
        if (IsAppLocked) return null;
        BrulionCanvasNodeModel? hit = BrulionCanvasHelpers.HitTestNode(SelectedCanvas, CanvasViewport, screenX, screenY);
        SelectedCanvasNodeId = hit?.Id ?? string.Empty;
        return hit;
    }

    public bool AddCanvasNode(string kind, string labelOrFile, double x, double y, double width = 200.0, double height = 96.0)
    {
        if (IsAppLocked)
        {
            return false;
        }
        if (SelectedCanvas is null)
        {
            CanvasErrorMessage = Locale switch
            {
                "pl" => "Najpierw otwórz tablicę Canvas.",
                "de" => "Öffnen Sie zuerst ein Canvas-Board.",
                _ => "Open a Canvas board first.",
            };
            return false;
        }
        if (!double.IsFinite(x) || !double.IsFinite(y) || !double.IsFinite(width) || !double.IsFinite(height) || width <= 0.0 || height <= 0.0)
        {
            CanvasErrorMessage = "Canvas node geometry must be finite and positive.";
            return false;
        }

        string normKind = BrulionCanvasHelpers.NormalizeNodeKind(kind);
        string textOrFile = (labelOrFile ?? string.Empty).Trim();
        string file = string.Empty;
        if (normKind == "file")
        {
            try
            {
                file = NormalizeNotePath(textOrFile);
            }
            catch (ArgumentException ex)
            {
                CanvasErrorMessage = BrulionWave2Errors.FormatUnsafeLinkError(textOrFile, Locale);
                StatusMessage = ex.Message;
                return false;
            }
        }
        else if (normKind == "link" && !BrulionCanvasHelpers.IsSafeCanvasUrl(textOrFile))
        {
            CanvasErrorMessage = BrulionWave2Errors.FormatUnsafeLinkError(textOrFile, Locale);
            return false;
        }

        string newId;
        do
        {
            newId = $"n{_canvasNextNodeSeq++}";
        }
        while (SelectedCanvas.Nodes.Any(n => string.Equals(n.Id, newId, StringComparison.Ordinal)));

        var newNode = new BrulionCanvasNodeModel(newId, normKind, textOrFile, file, x, y, width, height);
        var updatedNodes = SelectedCanvas.Nodes.ToList();
        updatedNodes.Add(newNode);
        SelectedCanvas = SelectedCanvas with { Nodes = updatedNodes };
        ReplaceCollection(CanvasNodes, updatedNodes);
        SelectedCanvasNodeId = newId;
        IsCanvasDirty = true;
        CanvasErrorMessage = string.Empty;
        CanvasStatusMessage = $"Added node {newId}";
        return true;
    }

    public bool MoveCanvasNode(string nodeId, double newX, double newY)
    {
        if (IsAppLocked || SelectedCanvas is null || string.IsNullOrWhiteSpace(nodeId)
            || !double.IsFinite(newX) || !double.IsFinite(newY))
        {
            return false;
        }
        var nodes = SelectedCanvas.Nodes.ToList();
        int idx = nodes.FindIndex(n => string.Equals(n.Id, nodeId, StringComparison.Ordinal));
        if (idx < 0)
        {
            return false;
        }
        nodes[idx] = nodes[idx] with { X = newX, Y = newY };
        SelectedCanvas = SelectedCanvas with { Nodes = nodes };
        ReplaceCollection(CanvasNodes, nodes);
        OnPropertyChanged(nameof(SelectedCanvasNode));
        IsCanvasDirty = true;
        CanvasErrorMessage = string.Empty;
        return true;
    }

    public bool NudgeSelectedCanvasNode(double dx, double dy)
    {
        BrulionCanvasNodeModel? node = SelectedCanvasNode;
        if (node is null)
        {
            return false;
        }
        return MoveCanvasNode(node.Id, node.X + dx, node.Y + dy);
    }

    public bool DeleteCanvasNode(string nodeId)
    {
        if (IsAppLocked || SelectedCanvas is null || string.IsNullOrWhiteSpace(nodeId))
        {
            return false;
        }
        var nodes = SelectedCanvas.Nodes.ToList();
        int removed = nodes.RemoveAll(n => string.Equals(n.Id, nodeId, StringComparison.Ordinal));
        if (removed == 0)
        {
            return false;
        }
        // Remove incident edges to preserve JSON Canvas referential integrity (no dangling edges).
        var edges = SelectedCanvas.Edges
            .Where(e => !string.Equals(e.FromNode, nodeId, StringComparison.Ordinal)
                && !string.Equals(e.ToNode, nodeId, StringComparison.Ordinal))
            .ToList();
        SelectedCanvas = SelectedCanvas with { Nodes = nodes, Edges = edges };
        ReplaceCollection(CanvasNodes, nodes);
        ReplaceCollection(CanvasEdges, edges);
        if (string.Equals(SelectedCanvasNodeId, nodeId, StringComparison.Ordinal))
        {
            SelectedCanvasNodeId = string.Empty;
        }
        IsCanvasDirty = true;
        CanvasErrorMessage = string.Empty;
        return true;
    }

    public BrulionRpcResponse ActivateCanvasNode(string nodeId)
    {
        if (IsAppLocked)
        {
            return AppLockedResponse("canvas.activateNode");
        }
        BrulionCanvasNodeModel? node = SelectedCanvas?.Nodes.FirstOrDefault(
            n => string.Equals(n.Id, nodeId, StringComparison.Ordinal));
        if (node is null)
        {
            return new BrulionRpcResponse(
                BrulionStatus.RpcError,
                "{\"code\":\"not_found\",\"error_message\":\"Canvas node not found.\"}");
        }

        SelectedCanvasNodeId = node.Id;
        if (string.Equals(node.Kind, "file", StringComparison.OrdinalIgnoreCase)
            || !string.IsNullOrWhiteSpace(node.File))
        {
            string rawPath = !string.IsNullOrWhiteSpace(node.File) ? node.File : node.Label;
            string safePath;
            try
            {
                safePath = NormalizeNotePath(rawPath);
            }
            catch (ArgumentException)
            {
                string msg = BrulionWave2Errors.FormatUnsafeLinkError(rawPath, Locale);
                CanvasErrorMessage = msg;
                StatusMessage = msg;
                return new BrulionRpcResponse(
                    BrulionStatus.RpcError,
                    $"{{\"code\":\"invalid_path\",\"error_code\":\"invalid_path\",\"message\":\"{EscapeJson(msg)}\"}}");
            }
            CanvasErrorMessage = string.Empty;
            return NavigateTo(BrulionDestinationKind.Page, safePath);
        }

        if (string.Equals(node.Kind, "link", StringComparison.OrdinalIgnoreCase))
        {
            if (!BrulionCanvasHelpers.IsSafeCanvasUrl(node.Label))
            {
                string msg = BrulionWave2Errors.FormatUnsafeLinkError(node.Label, Locale);
                CanvasErrorMessage = msg;
                StatusMessage = msg;
                return new BrulionRpcResponse(
                    BrulionStatus.RpcError,
                    $"{{\"code\":\"unsafe_url\",\"error_code\":\"unsafe_url\",\"message\":\"{EscapeJson(msg)}\"}}");
            }
            CanvasErrorMessage = string.Empty;
            CanvasStatusMessage = $"Link ready: {node.Label}";
            return new BrulionRpcResponse(
                BrulionStatus.Ok,
                $"{{\"kind\":\"link\",\"url\":\"{EscapeJson(node.Label)}\"}}");
        }

        CanvasStatusMessage = node.DisplayLabel;
        return new BrulionRpcResponse(
            BrulionStatus.Ok,
            $"{{\"kind\":\"{EscapeJson(node.Kind)}\",\"id\":\"{EscapeJson(node.Id)}\"}}");
    }

    public BrulionRpcResponse SaveActiveCanvas()
    {
        if (IsAppLocked)
        {
            return AppLockedResponse("canvas.save");
        }
        if (SelectedCanvas is null || string.IsNullOrWhiteSpace(SelectedCanvas.Path))
        {
            return new BrulionRpcResponse(
                BrulionStatus.RpcError,
                "{\"code\":\"no_canvas\",\"error_message\":\"No active canvas board selected.\"}");
        }

        string canvasJson;
        try
        {
            canvasJson = BrulionCanvasHelpers.SerializeCanvasJson(SelectedCanvas);
        }
        catch (ArgumentException ex)
        {
            string msg = BrulionWave2Errors.FormatCanvasSaveError(ex.Message, Locale);
            CanvasErrorMessage = msg;
            StatusMessage = msg;
            LiveAnnouncementText = msg;
            return new BrulionRpcResponse(
                BrulionStatus.RpcError,
                $"{{\"code\":\"invalid_canvas\",\"error_code\":\"invalid_canvas\",\"message\":\"{EscapeJson(msg)}\"}}");
        }

        BrulionRpcResponse resp = SaveCanvasOverride is not null
            ? SaveCanvasOverride(SelectedCanvas.Path, canvasJson)
            : Domain.SaveCanvas(SelectedCanvas.Path, canvasJson);

        if (!resp.IsOk)
        {
            // Preserve IsCanvasDirty = true and surface honest error message.
            string rawErr = resp.ExtractErrorMessage() ?? resp.ExtractErrorCode() ?? resp.Status.ToString();
            string msg = BrulionWave2Errors.FormatCanvasSaveError(rawErr, Locale);
            CanvasErrorMessage = msg;
            StatusMessage = msg;
            LiveAnnouncementText = msg;
            return resp;
        }

        IsCanvasDirty = false;
        CanvasErrorMessage = string.Empty;
        CanvasStatusMessage = Locale switch
        {
            "pl" => $"Zapisano {SelectedCanvas.Path}.",
            "de" => $"Gespeichert: {SelectedCanvas.Path}.",
            _ => $"Saved {SelectedCanvas.Path}.",
        };
        StatusMessage = CanvasStatusMessage;
        LiveAnnouncementText = CanvasStatusMessage;
        _ = PollEvents();
        return resp;
    }

    public void GraphPanBy(double dx, double dy)
    {
        if (IsAppLocked) return;
        GraphViewport.PanBy(dx, dy);
        OnPropertyChanged(nameof(GraphPanLabel));
    }

    public void GraphZoomBy(double delta)
    {
        if (IsAppLocked) return;
        GraphViewport.ZoomBy(delta);
        OnPropertyChanged(nameof(GraphZoomLabel));
    }

    public void GraphSetZoom(double zoom)
    {
        if (IsAppLocked) return;
        GraphViewport.SetZoom(zoom);
        OnPropertyChanged(nameof(GraphZoomLabel));
    }

    public void GraphResetViewport()
    {
        if (IsAppLocked) return;
        GraphViewport.Reset();
        OnPropertyChanged(nameof(GraphZoomLabel));
        OnPropertyChanged(nameof(GraphPanLabel));
    }

    public void SelectGraphNode(string? nodeId)
    {
        if (IsAppLocked) return;
        SelectedGraphNodeId = !string.IsNullOrWhiteSpace(nodeId)
            && GraphData.Nodes.Any(n => string.Equals(n.Id, nodeId, StringComparison.Ordinal))
            ? nodeId
            : string.Empty;
    }

    public BrulionGraphLayoutNode? HitTestAndSelectGraphNode(double screenX, double screenY)
    {
        if (IsAppLocked) return null;
        BrulionGraphLayoutNode? hit = BrulionCanvasHelpers.HitTestGraphNode(GraphLayoutNodes, GraphViewport, screenX, screenY);
        SelectedGraphNodeId = hit?.Id ?? string.Empty;
        return hit;
    }

    public BrulionRpcResponse ActivateGraphNode(string nodeId)
    {
        if (IsAppLocked)
        {
            return AppLockedResponse("graph.activateNode");
        }
        string safePath;
        try
        {
            safePath = NormalizeNotePath(nodeId);
        }
        catch (ArgumentException)
        {
            string msg = BrulionWave2Errors.FormatUnsafeLinkError(nodeId, Locale);
            StatusMessage = msg;
            return new BrulionRpcResponse(
                BrulionStatus.RpcError,
                $"{{\"code\":\"invalid_path\",\"error_code\":\"invalid_path\",\"message\":\"{EscapeJson(msg)}\"}}");
        }
        SelectedGraphNodeId = safePath;
        return NavigateTo(BrulionDestinationKind.Page, safePath);
    }

    // ── Wave 2: Declarative Extension ViewTree Renderer ──────────────────────

    public BrulionRpcResponse RenderExtensionView(string extId, string viewId)
    {
        if (IsAppLocked)
        {
            return AppLockedResponse("extensions.sandboxRenderView");
        }
        ActiveExtensionViewExtId = (extId ?? string.Empty).Trim();
        ActiveExtensionViewId = (viewId ?? string.Empty).Trim();
        BrulionRpcResponse resp = Domain.SandboxRenderExtensionView(ActiveExtensionViewExtId, ActiveExtensionViewId);
        if (!resp.IsOk)
        {
            ExtensionViewNodes.Clear();
            ExtensionViewTitle = string.Empty;
            string code = resp.ExtractErrorCode() ?? resp.Status.ToString();
            string rawMsg = resp.ExtractErrorMessage() ?? string.Empty;
            string msg = BrulionWave2Errors.FormatExtensionError(code, rawMsg, Locale);
            ExtensionViewErrorMessage = msg;
            ExtensionViewStatusMessage = string.Empty;
            StatusMessage = msg;
            RecordFailClosedIfAny("extensions.sandboxRenderView", resp);
            return resp;
        }

        _ = LoadExtensionViewTreeJson(resp.Json, ActiveExtensionViewExtId, ActiveExtensionViewId);
        return resp;
    }

    public BrulionViewTreeDecodeResult LoadExtensionViewTreeJson(string viewTreeJson, string extId = "", string viewId = "")
    {
        if (IsAppLocked)
        {
            return new BrulionViewTreeDecodeResult(false, extId, viewId, string.Empty, null, [], "app_locked", "Brulion is locked.");
        }
        BrulionViewTreeDecodeResult decoded = BrulionViewTreeDecoder.Decode(viewTreeJson, extId, viewId);
        if (!decoded.IsOk)
        {
            ExtensionViewNodes.Clear();
            ExtensionViewTitle = string.Empty;
            string msg = BrulionWave2Errors.FormatExtensionError(decoded.ErrorCode, decoded.ErrorMessage, Locale);
            ExtensionViewErrorMessage = msg;
            ExtensionViewStatusMessage = string.Empty;
            StatusMessage = msg;
            return decoded;
        }

        ActiveExtensionViewExtId = decoded.ExtId;
        ActiveExtensionViewId = decoded.ViewId;
        ExtensionViewTitle = decoded.Title;
        ReplaceCollection(ExtensionViewNodes, decoded.FlatNodes);
        _extensionViewInputs.Clear();
        _extensionViewToggles.Clear();
        foreach (BrulionViewTreeNode node in decoded.FlatNodes)
        {
            if (node.IsInput) _extensionViewInputs[node.Id] = node.Value;
            if (node.IsToggle) _extensionViewToggles[node.Id] = node.Checked;
        }
        ExtensionViewErrorMessage = string.Empty;
        ExtensionViewStatusMessage = Locale switch
        {
            "pl" => $"Wyrenderowano widok: {decoded.Title} ({decoded.FlatNodes.Count} elem.)",
            "de" => $"Ansicht gerendert: {decoded.Title} ({decoded.FlatNodes.Count} Elem.)",
            _ => $"Rendered view: {decoded.Title} ({decoded.FlatNodes.Count} items)",
        };
        StatusMessage = ExtensionViewStatusMessage;
        return decoded;
    }

    public BrulionRpcResponse InvokeExtensionViewAction(string extId, string actionId, string args = "")
    {
        if (IsAppLocked)
        {
            return AppLockedResponse("extensions.runCommand");
        }
        string cleanExt = string.IsNullOrWhiteSpace(extId) ? ActiveExtensionViewExtId : extId.Trim();
        string cleanAction = (actionId ?? string.Empty).Trim();
        if (string.IsNullOrWhiteSpace(cleanExt) || string.IsNullOrWhiteSpace(cleanAction))
        {
            string msg = "Extension ID and command ID are required.";
            ExtensionViewErrorMessage = msg;
            return new BrulionRpcResponse(
                BrulionStatus.RpcError,
                $"{{\"code\":\"invalid_params\",\"error_code\":\"invalid_params\",\"message\":\"{EscapeJson(msg)}\"}}");
        }
        BrulionRpcResponse resp = Domain.RunExtensionCommand(cleanExt, cleanAction, args);
        if (!resp.IsOk)
        {
            string code = resp.ExtractErrorCode() ?? resp.Status.ToString();
            string rawMsg = resp.ExtractErrorMessage() ?? string.Empty;
            string msg = BrulionWave2Errors.FormatExtensionError(code, rawMsg, Locale);
            ExtensionViewErrorMessage = msg;
            StatusMessage = msg;
            RecordFailClosedIfAny("extensions.runCommand", resp);
            return resp;
        }

        ExtensionViewErrorMessage = string.Empty;
        ExtensionViewStatusMessage = Locale switch
        {
            "pl" => $"Wykonano polecenie {cleanAction}.",
            "de" => $"Befehl {cleanAction} ausgeführt.",
            _ => $"Executed command {cleanAction}.",
        };
        StatusMessage = ExtensionViewStatusMessage;
        return resp;
    }

    public void SetExtensionViewInput(string controlId, string value)
    {
        if (IsAppLocked || string.IsNullOrWhiteSpace(controlId)) return;
        _extensionViewInputs[controlId] = value ?? string.Empty;
        OnPropertyChanged(nameof(ExtensionViewInputs));
    }

    public void ToggleExtensionViewControl(string controlId, bool value)
    {
        if (IsAppLocked || string.IsNullOrWhiteSpace(controlId)) return;
        _extensionViewToggles[controlId] = value;
        OnPropertyChanged(nameof(ExtensionViewToggles));
    }

    public BrulionRpcResponse ActivateExtensionViewLink(string target)
    {
        if (IsAppLocked)
        {
            return AppLockedResponse("extension.openLink");
        }
        if (!BrulionViewTreeDecoder.IsSafeExtensionLink(target))
        {
            string msg = BrulionWave2Errors.FormatUnsafeLinkError(target, Locale);
            ExtensionViewErrorMessage = msg;
            StatusMessage = msg;
            return new BrulionRpcResponse(
                BrulionStatus.RpcError,
                $"{{\"code\":\"view_tree_unsafe_link\",\"error_code\":\"view_tree_unsafe_link\",\"message\":\"{EscapeJson(msg)}\"}}");
        }

        string trimmed = target.Trim();
        if (trimmed.Contains(':', StringComparison.Ordinal))
        {
            ExtensionViewErrorMessage = string.Empty;
            ExtensionViewStatusMessage = $"Safe external link: {trimmed}";
            return new BrulionRpcResponse(BrulionStatus.Ok, $"{{\"url\":\"{EscapeJson(trimmed)}\"}}");
        }

        string safePath = NormalizeNotePath(trimmed);
        ExtensionViewErrorMessage = string.Empty;
        return NavigateTo(BrulionDestinationKind.Page, safePath);
    }

    // ── Wave 2: Excalidraw-Compatible DrawingBoard ───────────────────────────

    public BrulionRpcResponse SaveDrawingBoard(string path)
    {
        if (IsAppLocked)
        {
            return AppLockedResponse("drawing.save");
        }
        string safePath;
        try
        {
            safePath = NormalizeNotePath(path);
        }
        catch (ArgumentException ex)
        {
            return new BrulionRpcResponse(
                BrulionStatus.RpcError,
                $"{{\"code\":\"invalid_path\",\"error_code\":\"invalid_path\",\"message\":\"{EscapeJson(ex.Message)}\"}}");
        }
        return Auxiliary.SaveDrawingDocument(safePath, DrawingBoard);
    }

    // ── Wave 2: Code Mode Git-Diff Viewer & Host-Wired PTY Panel ─────────────

    public void LoadCodeDiff(string? unifiedDiff)
    {
        if (IsAppLocked)
        {
            return;
        }
        List<BrulionDiffFile> parsed = BrulionGitDiffParser.Parse(unifiedDiff);
        ReplaceCollection(CodeDiffFiles, parsed);
        if (parsed.Count == 0)
        {
            SelectedCodeDiffFile = null;
            CodeDiffLines.Clear();
            CodeDiffErrorMessage = string.Empty;
            CodeDiffStatusMessage = Locale switch
            {
                "pl" => "Brak zmian w diffie Git.",
                "de" => "Keine Änderungen im Git-Diff.",
                _ => "No changes in git diff.",
            };
            return;
        }

        CodeDiffErrorMessage = string.Empty;
        SelectCodeDiffFile(parsed[0].DisplayPath);
        int totalAdd = parsed.Sum(f => f.Additions);
        int totalDel = parsed.Sum(f => f.Deletions);
        CodeDiffStatusMessage = Locale switch
        {
            "pl" => $"{parsed.Count} plików (+{totalAdd} −{totalDel})",
            "de" => $"{parsed.Count} Dateien (+{totalAdd} −{totalDel})",
            _ => $"{parsed.Count} file(s) (+{totalAdd} −{totalDel})",
        };
    }

    public void SelectCodeDiffFile(string? path)
    {
        if (IsAppLocked)
        {
            return;
        }
        BrulionDiffFile? match = string.IsNullOrWhiteSpace(path)
            ? CodeDiffFiles.FirstOrDefault()
            : CodeDiffFiles.FirstOrDefault(f => string.Equals(f.DisplayPath, path, StringComparison.Ordinal));
        SelectedCodeDiffFile = match;
        if (match is null)
        {
            CodeDiffLines.Clear();
            return;
        }
        ReplaceCollection(CodeDiffLines, match.AllLines);
    }

    public BrulionRpcResponse OpenPtySession(int cols = 80, int rows = 24, string cwd = "")
    {
        if (IsAppLocked)
        {
            return AppLockedResponse("pty.open");
        }
        int clampedCols = Math.Clamp(cols, 10, 500);
        int clampedRows = Math.Clamp(rows, 4, 200);
        PtyCols = clampedCols;
        PtyRows = clampedRows;

        string trimmedCwd = (cwd ?? string.Empty).Trim();
        string payload = string.IsNullOrEmpty(trimmedCwd)
            ? $"{{\"op\":\"pty_spawn\",\"cols\":{clampedCols},\"rows\":{clampedRows}}}"
            : $"{{\"op\":\"pty_spawn\",\"cols\":{clampedCols},\"rows\":{clampedRows},\"cwd\":\"{EscapeJson(trimmedCwd)}\"}}";
        BrulionRpcResponse resp = CallHostEffect("host_pty_required", payload);
        if (!resp.IsOk)
        {
            ApplyPtyFailure(resp, isUnavailable: resp.RequiresHostRuntime || resp.IsFailClosedBoundary);
            return resp;
        }

        string sessionId = ExtractJsonStringField(resp.Json, "sessionId", "session_id", "id");
        if (string.IsNullOrWhiteSpace(sessionId))
        {
            var invalid = new BrulionRpcResponse(
                BrulionStatus.RpcError,
                "{\"code\":\"invalid_pty_response\",\"error_code\":\"invalid_pty_response\",\"message\":\"Host PTY runtime did not return a sessionId.\"}");
            ApplyPtyFailure(invalid, isUnavailable: false);
            return invalid;
        }

        PtySessionId = sessionId;
        PtyState = BrulionPtySessionState.Open;
        PtyOutputLines.Clear();
        _ptyNextSeq = 1;
        PtyHasError = false;
        PtyErrorMessage = string.Empty;
        PtyStatusMessage = Locale switch
        {
            "pl" => $"Sesja PTY otwarta ({clampedCols}×{clampedRows}).",
            "de" => $"PTY-Sitzung geöffnet ({clampedCols}×{clampedRows}).",
            _ => $"PTY session open ({clampedCols}×{clampedRows}).",
        };
        StatusMessage = PtyStatusMessage;
        _ = ReadCodePty(50);
        return resp;
    }

    public BrulionRpcResponse SendPtyInput(string data)
    {
        if (IsAppLocked)
        {
            return AppLockedResponse("pty.write");
        }
        if (!PtyIsOpen)
        {
            string msg = BrulionWave2Errors.FormatPtyError("pty_not_open", string.Empty, Locale);
            var closedResp = new BrulionRpcResponse(
                BrulionStatus.RpcError,
                $"{{\"code\":\"pty_not_open\",\"error_code\":\"pty_not_open\",\"message\":\"{EscapeJson(msg)}\"}}");
            PtyHasError = true;
            PtyErrorMessage = msg;
            StatusMessage = msg;
            return closedResp;
        }

        string payload =
            $"{{\"op\":\"pty_write\",\"sessionId\":\"{EscapeJson(PtySessionId)}\",\"data\":\"{EscapeJson(data ?? string.Empty)}\"}}";
        BrulionRpcResponse resp = CallHostEffect("host_pty_required", payload);
        if (!resp.IsOk)
        {
            ApplyPtyFailure(resp, isUnavailable: resp.RequiresHostRuntime || resp.IsFailClosedBoundary);
            return resp;
        }

        PtyHasError = false;
        PtyErrorMessage = string.Empty;
        string output = ExtractJsonStringField(resp.Json, "output", "data");
        if (!string.IsNullOrEmpty(output))
        {
            AppendPtyOutput("stdout", output);
        }
        _ = ReadCodePty(50);
        return resp;
    }

    public BrulionRpcResponse ReadCodePty(int timeoutMs = 50)
    {
        if (IsAppLocked)
        {
            return AppLockedResponse("pty.read");
        }
        if (!PtyIsOpen)
        {
            string msg = BrulionWave2Errors.FormatPtyError("pty_not_open", string.Empty, Locale);
            var closedResp = new BrulionRpcResponse(
                BrulionStatus.RpcError,
                $"{{\"code\":\"pty_not_open\",\"error_code\":\"pty_not_open\",\"message\":\"{EscapeJson(msg)}\"}}");
            PtyHasError = true;
            PtyErrorMessage = msg;
            StatusMessage = msg;
            return closedResp;
        }

        int clampedTimeout = Math.Clamp(timeoutMs, 0, 5000);
        string payload =
            $"{{\"op\":\"pty_read\",\"sessionId\":\"{EscapeJson(PtySessionId)}\",\"timeoutMs\":{clampedTimeout}}}";
        BrulionRpcResponse resp = CallHostEffect("host_pty_required", payload);
        if (!resp.IsOk)
        {
            ApplyPtyFailure(resp, isUnavailable: resp.RequiresHostRuntime || resp.IsFailClosedBoundary);
            return resp;
        }

        PtyHasError = false;
        PtyErrorMessage = string.Empty;
        ApplyPtyReadPayload(resp.Json);
        return resp;
    }

    public BrulionRpcResponse ResizePtySession(int cols, int rows)
    {
        if (IsAppLocked)
        {
            return AppLockedResponse("pty.resize");
        }
        int clampedCols = Math.Clamp(cols, 10, 500);
        int clampedRows = Math.Clamp(rows, 4, 200);
        PtyCols = clampedCols;
        PtyRows = clampedRows;

        if (!PtyIsOpen)
        {
            string msg = BrulionWave2Errors.FormatPtyError("pty_not_open", string.Empty, Locale);
            PtyHasError = true;
            PtyErrorMessage = msg;
            return new BrulionRpcResponse(
                BrulionStatus.RpcError,
                $"{{\"code\":\"pty_not_open\",\"error_code\":\"pty_not_open\",\"message\":\"{EscapeJson(msg)}\"}}");
        }

        string payload =
            $"{{\"op\":\"pty_resize\",\"sessionId\":\"{EscapeJson(PtySessionId)}\",\"cols\":{clampedCols},\"rows\":{clampedRows}}}";
        BrulionRpcResponse resp = CallHostEffect("host_pty_required", payload);
        if (!resp.IsOk)
        {
            ApplyPtyFailure(resp, isUnavailable: resp.RequiresHostRuntime || resp.IsFailClosedBoundary);
            return resp;
        }

        PtyHasError = false;
        PtyErrorMessage = string.Empty;
        PtyStatusMessage = Locale switch
        {
            "pl" => $"Zmieniono rozmiar PTY ({clampedCols}×{clampedRows}).",
            "de" => $"PTY-Größe geändert ({clampedCols}×{clampedRows}).",
            _ => $"PTY resized ({clampedCols}×{clampedRows}).",
        };
        return resp;
    }

    public BrulionRpcResponse ClosePtySession()
    {
        if (IsAppLocked)
        {
            return AppLockedResponse("pty.close");
        }
        if (string.IsNullOrEmpty(PtySessionId))
        {
            PtyState = BrulionPtySessionState.Closed;
            return new BrulionRpcResponse(BrulionStatus.Ok, "{\"closed\":true}");
        }

        string sid = PtySessionId;
        string payload = $"{{\"op\":\"pty_kill\",\"sessionId\":\"{EscapeJson(sid)}\"}}";
        BrulionRpcResponse resp = CallHostEffect("host_pty_required", payload);
        PtySessionId = string.Empty;
        PtyState = BrulionPtySessionState.Closed;
        if (!resp.IsOk)
        {
            ApplyPtyFailure(resp, isUnavailable: resp.RequiresHostRuntime || resp.IsFailClosedBoundary);
            return resp;
        }
        PtyHasError = false;
        PtyErrorMessage = string.Empty;
        PtyStatusMessage = Locale switch
        {
            "pl" => "Sesja PTY zamknięta.",
            "de" => "PTY-Sitzung geschlossen.",
            _ => "PTY session closed.",
        };
        return resp;
    }

    private void ApplyPtyReadPayload(string? json)
    {
        if (string.IsNullOrWhiteSpace(json))
        {
            return;
        }
        try
        {
            using JsonDocument doc = JsonDocument.Parse(json);
            if (doc.RootElement.ValueKind != JsonValueKind.Object)
            {
                return;
            }
            JsonElement root = doc.RootElement;

            List<string>? screenLines = null;
            if (root.TryGetProperty("lines", out JsonElement linesEl) && linesEl.ValueKind == JsonValueKind.Array)
            {
                var parsed = new List<string>();
                foreach (JsonElement item in linesEl.EnumerateArray())
                {
                    if (item.ValueKind == JsonValueKind.String)
                    {
                        parsed.Add(item.GetString() ?? string.Empty);
                    }
                }
                while (parsed.Count > 0 && string.IsNullOrWhiteSpace(parsed[^1]))
                {
                    parsed.RemoveAt(parsed.Count - 1);
                }
                if (parsed.Count > 0)
                {
                    screenLines = parsed;
                }
            }

            if (screenLines is null
                && root.TryGetProperty("text", out JsonElement textEl)
                && textEl.ValueKind == JsonValueKind.String)
            {
                string textVal = textEl.GetString() ?? string.Empty;
                if (!string.IsNullOrWhiteSpace(textVal))
                {
                    var parsed = textVal
                        .Replace("\r\n", "\n", StringComparison.Ordinal)
                        .Replace('\r', '\n')
                        .Split('\n')
                        .ToList();
                    while (parsed.Count > 0 && string.IsNullOrWhiteSpace(parsed[^1]))
                    {
                        parsed.RemoveAt(parsed.Count - 1);
                    }
                    if (parsed.Count > 0)
                    {
                        screenLines = parsed;
                    }
                }
            }

            if (screenLines is not null)
            {
                ReplacePtyOutputLines(screenLines);
            }
            else
            {
                string rawOut = ExtractJsonStringField(json, "raw", "output");
                if (!string.IsNullOrEmpty(rawOut))
                {
                    AppendPtyOutput("stdout", rawOut);
                }
            }

            bool exited =
                (root.TryGetProperty("exited", out JsonElement exitedEl) && exitedEl.ValueKind == JsonValueKind.True)
                || (root.TryGetProperty("running", out JsonElement runningEl) && runningEl.ValueKind == JsonValueKind.False);
            if (exited)
            {
                int? exitCode = null;
                if (root.TryGetProperty("exitCode", out JsonElement ecEl) && ecEl.ValueKind == JsonValueKind.Number && ecEl.TryGetInt32(out int ec))
                {
                    exitCode = ec;
                }
                else if (root.TryGetProperty("exit_code", out JsonElement ecSnakeEl) && ecSnakeEl.ValueKind == JsonValueKind.Number && ecSnakeEl.TryGetInt32(out int ecSnake))
                {
                    exitCode = ecSnake;
                }
                PtySessionId = string.Empty;
                PtyState = BrulionPtySessionState.Closed;
                PtyStatusMessage = Locale switch
                {
                    "pl" => exitCode.HasValue ? $"Sesja PTY zakończona (kod {exitCode.Value})." : "Sesja PTY zakończona.",
                    "de" => exitCode.HasValue ? $"PTY-Sitzung beendet (Code {exitCode.Value})." : "PTY-Sitzung beendet.",
                    _ => exitCode.HasValue ? $"PTY session exited (code {exitCode.Value})." : "PTY session exited.",
                };
                StatusMessage = PtyStatusMessage;
            }
        }
        catch (JsonException)
        {
            // Malformed payload leaves existing terminal buffer intact.
        }
    }

    private void ReplacePtyOutputLines(IReadOnlyList<string> lines)
    {
        int start = lines.Count > MaxPtyOutputLines ? lines.Count - MaxPtyOutputLines : 0;
        PtyOutputLines.Clear();
        _ptyNextSeq = 1;
        for (int i = start; i < lines.Count; i++)
        {
            PtyOutputLines.Add(new BrulionPtyLine(_ptyNextSeq++, "stdout", lines[i]));
        }
    }

    private void ApplyPtyFailure(BrulionRpcResponse resp, bool isUnavailable)
    {
        string code = resp.ExtractErrorCode() ?? resp.Status.ToString();
        string rawMsg = resp.ExtractErrorMessage() ?? string.Empty;
        string msg = BrulionWave2Errors.FormatPtyError(code, rawMsg, Locale);
        PtyState = isUnavailable ? BrulionPtySessionState.Unavailable : BrulionPtySessionState.Error;
        PtyHasError = true;
        PtyErrorMessage = msg;
        PtyStatusMessage = string.Empty;
        StatusMessage = msg;
        LiveAnnouncementText = msg;
        RecordFailClosedIfAny("host_pty_required", resp);
    }

    private void AppendPtyOutput(string stream, string text)
    {
        string[] lines = text.Replace("\r\n", "\n", StringComparison.Ordinal).Replace('\r', '\n').Split('\n');
        foreach (string line in lines)
        {
            if (PtyOutputLines.Count >= MaxPtyOutputLines)
            {
                PtyOutputLines.RemoveAt(0);
            }
            PtyOutputLines.Add(new BrulionPtyLine(_ptyNextSeq++, stream, line));
        }
    }

    private static string ExtractJsonStringField(string? json, params string[] keys)
    {
        if (string.IsNullOrWhiteSpace(json)) return string.Empty;
        try
        {
            using JsonDocument doc = JsonDocument.Parse(json);
            if (doc.RootElement.ValueKind != JsonValueKind.Object) return string.Empty;
            foreach (string key in keys)
            {
                if (doc.RootElement.TryGetProperty(key, out JsonElement p) && p.ValueKind == JsonValueKind.String)
                {
                    return p.GetString() ?? string.Empty;
                }
            }
        }
        catch (JsonException)
        {
            return string.Empty;
        }
        return string.Empty;
    }

    private void ApplyLoadedCanvasDoc(BrulionCanvasDocModel? doc)
    {
        SelectedCanvas = doc;
        CanvasViewport.Reset();
        OnPropertyChanged(nameof(CanvasZoomLabel));
        OnPropertyChanged(nameof(CanvasPanLabel));
        SelectedCanvasNodeId = string.Empty;
        IsCanvasDirty = false;
        CanvasErrorMessage = string.Empty;
        if (doc is null)
        {
            CanvasNodes.Clear();
            CanvasEdges.Clear();
            CanvasStatusMessage = string.Empty;
            return;
        }
        ReplaceCollection(CanvasNodes, doc.Nodes);
        ReplaceCollection(CanvasEdges, doc.Edges);
        CanvasStatusMessage = doc.Summary;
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
        bool changedDoc = PdfInfo is null || !string.Equals(PdfInfo.Path, path, StringComparison.Ordinal);
        BrulionRpcResponse resp = Domain.InspectPdf(path);
        PdfInfo = BrulionJsonDecoders.DecodePdfInfo(path, resp);
        if (changedDoc)
        {
            PdfCurrentPage = 1;
            PdfRenderedPage = null;
            PdfRenderHasError = false;
            PdfRenderErrorCode = string.Empty;
            PdfRenderStatusMessage = string.Empty;
        }
        OnPropertyChanged(nameof(PdfPageLabel));
        RecordFailClosedIfAny("pdf_inspect", resp);
        return resp;
    }

    // -------------------------------------------------------------------------
    // Wave 1: Interactive Block Outliner & Inline Markdown
    // -------------------------------------------------------------------------

    public void SetOutlinerMode(bool enabled)
    {
        if (IsAppLocked)
        {
            return;
        }
        IsOutlinerMode = enabled;
        if (enabled)
        {
            RebuildOutlineBlocks();
            FocusTargetAutomationId = "outliner.list";
        }
        else
        {
            FocusTargetAutomationId = "editor.body";
        }
        StatusMessage = Locale switch
        {
            "pl" => enabled ? "Tryb konspektu blokowego" : "Tryb źródłowy Markdown",
            "de" => enabled ? "Gliederungsmodus" : "Markdown-Quellmodus",
            _ => enabled ? "Block outliner mode" : "Raw Markdown source mode",
        };
    }

    public void ToggleOutlinerMode() => SetOutlinerMode(!IsOutlinerMode);

    public void SelectOutlineBlock(int blockIndex)
    {
        if (blockIndex < 0 || blockIndex >= OutlineBlocks.Count)
        {
            SelectedBlockIndex = -1;
            SelectedBlockEditText = string.Empty;
            return;
        }
        SelectedBlockIndex = blockIndex;
        SelectedBlockEditText = OutlineBlocks[blockIndex].Content;
    }

    public bool ToggleBlockFold(int blockIndex)
    {
        if (IsAppLocked || blockIndex < 0 || blockIndex >= OutlineBlocks.Count)
        {
            return false;
        }
        BrulionBlockNode node = OutlineBlocks[blockIndex];
        if (!node.IsFoldable)
        {
            return false;
        }
        if (!_collapsedBlockIds.Remove(node.Id))
        {
            _collapsedBlockIds.Add(node.Id);
        }
        RebuildOutlineBlocks();
        return true;
    }

    public bool ToggleOutlineTask(int blockIndex, bool persistNow = false)
    {
        if (IsAppLocked || blockIndex < 0 || blockIndex >= OutlineBlocks.Count)
        {
            return false;
        }
        if (OutlineBlocks[blockIndex].Kind != BrulionBlockKind.Task)
        {
            return false;
        }
        string updated = BrulionBlockParser.ToggleTask(EditorContent, blockIndex);
        if (string.Equals(updated, EditorContent, StringComparison.Ordinal))
        {
            return false;
        }
        EditorContent = updated;
        if (persistNow && !string.IsNullOrWhiteSpace(ActivePageId))
        {
            _ = SaveActivePage();
        }
        StatusMessage = Locale switch
        {
            "pl" => "Przełączono zadanie w konspekcie.",
            "de" => "Aufgabe in der Gliederung umgeschaltet.",
            _ => "Toggled task in outliner.",
        };
        return true;
    }

    public bool IndentOutlineBlock(int blockIndex)
    {
        if (IsAppLocked || blockIndex < 0 || blockIndex >= OutlineBlocks.Count)
        {
            return false;
        }
        string updated = BrulionBlockParser.IndentBlock(EditorContent, blockIndex);
        if (string.Equals(updated, EditorContent, StringComparison.Ordinal))
        {
            return false;
        }
        EditorContent = updated;
        SelectedBlockIndex = Math.Min(blockIndex, OutlineBlocks.Count - 1);
        return true;
    }

    public bool OutdentOutlineBlock(int blockIndex)
    {
        if (IsAppLocked || blockIndex < 0 || blockIndex >= OutlineBlocks.Count)
        {
            return false;
        }
        string updated = BrulionBlockParser.OutdentBlock(EditorContent, blockIndex);
        if (string.Equals(updated, EditorContent, StringComparison.Ordinal))
        {
            return false;
        }
        EditorContent = updated;
        SelectedBlockIndex = Math.Min(blockIndex, OutlineBlocks.Count - 1);
        return true;
    }

    public bool MoveOutlineBlockUp(int blockIndex)
    {
        if (IsAppLocked || blockIndex <= 0 || blockIndex >= OutlineBlocks.Count)
        {
            return false;
        }
        string updated = BrulionBlockParser.MoveBlockUp(EditorContent, blockIndex);
        if (string.Equals(updated, EditorContent, StringComparison.Ordinal))
        {
            return false;
        }
        EditorContent = updated;
        SelectedBlockIndex = Math.Max(0, blockIndex - 1);
        return true;
    }

    public bool MoveOutlineBlockDown(int blockIndex)
    {
        if (IsAppLocked || blockIndex < 0 || blockIndex >= OutlineBlocks.Count - 1)
        {
            return false;
        }
        string updated = BrulionBlockParser.MoveBlockDown(EditorContent, blockIndex);
        if (string.Equals(updated, EditorContent, StringComparison.Ordinal))
        {
            return false;
        }
        EditorContent = updated;
        SelectedBlockIndex = Math.Min(OutlineBlocks.Count - 1, blockIndex + 1);
        return true;
    }

    public bool EditOutlineBlock(int blockIndex, string newContent)
    {
        if (IsAppLocked || blockIndex < 0 || blockIndex >= OutlineBlocks.Count)
        {
            return false;
        }
        string updated = BrulionBlockParser.UpdateBlockContent(EditorContent, blockIndex, newContent);
        if (string.Equals(updated, EditorContent, StringComparison.Ordinal))
        {
            return false;
        }
        EditorContent = updated;
        SelectOutlineBlock(Math.Min(blockIndex, OutlineBlocks.Count - 1));
        return true;
    }

    public bool InsertOutlineBlockAfter(
        int blockIndex,
        string text = "",
        BrulionBlockKind kind = BrulionBlockKind.Bullet)
    {
        if (IsAppLocked)
        {
            return false;
        }
        string updated = BrulionBlockParser.InsertBlockAfter(EditorContent, blockIndex, text, kind);
        if (string.Equals(updated, EditorContent, StringComparison.Ordinal))
        {
            return false;
        }
        EditorContent = updated;
        int newIdx = Math.Clamp(blockIndex + 1, 0, Math.Max(0, OutlineBlocks.Count - 1));
        SelectOutlineBlock(newIdx);
        return true;
    }

    public bool DeleteOutlineBlock(int blockIndex)
    {
        if (IsAppLocked || blockIndex < 0 || blockIndex >= OutlineBlocks.Count)
        {
            return false;
        }
        string updated = BrulionBlockParser.DeleteBlock(EditorContent, blockIndex);
        EditorContent = updated;
        if (OutlineBlocks.Count == 0)
        {
            SelectedBlockIndex = -1;
            SelectedBlockEditText = string.Empty;
        }
        else
        {
            SelectOutlineBlock(Math.Min(blockIndex, OutlineBlocks.Count - 1));
        }
        return true;
    }

    public BrulionRpcResponse ActivateWikilink(string target)
    {
        if (IsAppLocked)
        {
            return AppLockedResponse("wikilink.activate");
        }
        if (string.IsNullOrWhiteSpace(target))
        {
            return new BrulionRpcResponse(
                BrulionStatus.InvalidArgument,
                "{\"code\":\"invalid_wikilink\",\"message\":\"Wikilink target must be non-empty.\"}");
        }

        string trimmed = target.Trim();
        int hashIdx = trimmed.IndexOf('#');
        if (hashIdx >= 0)
        {
            trimmed = trimmed[..hashIdx].Trim();
        }
        if (string.IsNullOrEmpty(trimmed))
        {
            return new BrulionRpcResponse(
                BrulionStatus.InvalidArgument,
                "{\"code\":\"invalid_wikilink\",\"message\":\"Wikilink page target is empty.\"}");
        }

        string withExt = trimmed.EndsWith(".md", StringComparison.OrdinalIgnoreCase)
            ? trimmed
            : $"{trimmed}.md";
        string normalized;
        try
        {
            normalized = NormalizeNotePath(withExt);
        }
        catch (ArgumentException ex)
        {
            StatusMessage = ex.Message;
            LiveAnnouncementText = Locale switch
            {
                "pl" => $"Nieprawidłowy link wiki: {target}",
                "de" => $"Ungültiger Wikilink: {target}",
                _ => $"Invalid wikilink target: {target}",
            };
            return new BrulionRpcResponse(
                BrulionStatus.InvalidArgument,
                $"{{\"code\":\"invalid_wikilink\",\"message\":\"{EscapeJson(ex.Message)}\"}}");
        }

        // Resolve case-insensitive match against existing notebook pages first so `[[Gdańsk-Żółw]]`
        // finds `Projekty/Gdańsk-Żółw.md`.
        string resolved = ResolveWikilinkTarget(normalized, trimmed);
        BrulionRpcResponse resp = OpenNote(resolved);
        if (!resp.IsOk)
        {
            LiveAnnouncementText = Locale switch
            {
                "pl" => $"Nie udało się otworzyć linku [[{target}]].",
                "de" => $"Wikilink [[{target}]] konnte nicht geöffnet werden.",
                _ => $"Could not open wikilink [[{target}]].",
            };
            StatusMessage = LiveAnnouncementText;
        }
        return resp;
    }

    public BrulionRpcResponse ActivateTag(string tag)
    {
        if (IsAppLocked)
        {
            return AppLockedResponse("tag.activate");
        }
        string clean = (tag ?? string.Empty).Trim().TrimStart('#');
        if (string.IsNullOrWhiteSpace(clean))
        {
            return new BrulionRpcResponse(
                BrulionStatus.InvalidArgument,
                "{\"code\":\"invalid_tag\",\"message\":\"Tag must be non-empty.\"}");
        }
        SearchQuery = $"#{clean}";
        _ = Search(SearchQuery);
        BrulionRpcResponse navResp = NavigateTo(BrulionDestinationKind.Search);
        StatusMessage = Locale switch
        {
            "pl" => $"Filtr tagu: #{clean}",
            "de" => $"Schlagwortfilter: #{clean}",
            _ => $"Tag filter: #{clean}",
        };
        return navResp;
    }

    // -------------------------------------------------------------------------
    // Wave 1: Editable Bases Table
    // -------------------------------------------------------------------------

    public void SelectBaseRow(int visibleRowIndex)
    {
        if (visibleRowIndex < 0 || visibleRowIndex >= BaseEditableRows.Count)
        {
            SelectedBaseRowIndex = -1;
            BaseCellEditValue = string.Empty;
            return;
        }
        SelectedBaseRowIndex = visibleRowIndex;
        if (!string.IsNullOrWhiteSpace(SelectedBaseColumnId))
        {
            BaseCellEditValue = BaseEditableRows[visibleRowIndex].GetCellValue(SelectedBaseColumnId);
        }
    }

    public void SortBaseByColumn(string columnId, bool? descending = null)
    {
        if (string.IsNullOrWhiteSpace(columnId))
        {
            return;
        }
        if (descending.HasValue)
        {
            BaseSortDescending = descending.Value;
        }
        else if (string.Equals(BaseSortColumnId, columnId, StringComparison.OrdinalIgnoreCase))
        {
            BaseSortDescending = !BaseSortDescending;
        }
        else
        {
            BaseSortDescending = false;
        }
        BaseSortColumnId = columnId;
        RebuildVisibleBaseRows();
    }

    public bool AddBaseRow(string title, IReadOnlyDictionary<string, string>? initialCells = null)
    {
        if (IsAppLocked || string.IsNullOrWhiteSpace(title))
        {
            return false;
        }
        string cleanTitle = title.Trim();
        string noteName = cleanTitle.EndsWith(".md", StringComparison.OrdinalIgnoreCase)
            ? cleanTitle
            : $"{cleanTitle}.md";
        string path;
        try
        {
            path = NormalizeNotePath(noteName);
        }
        catch (ArgumentException ex)
        {
            BaseErrorMessage = ex.Message;
            return false;
        }

        if (_allBaseRows.Any(r => string.Equals(r.Path, path, StringComparison.OrdinalIgnoreCase)))
        {
            BaseErrorMessage = Locale switch
            {
                "pl" => $"Wiersz „{cleanTitle}” już istnieje w tabeli.",
                "de" => $"Zeile „{cleanTitle}” existiert bereits in der Tabelle.",
                _ => $"Row '{cleanTitle}' already exists in the table.",
            };
            return false;
        }

        string[] colIds = BaseColumns.Select(c => c.Id).Where(id => !string.IsNullOrWhiteSpace(id)).ToArray();
        var cellMap = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        foreach (string colId in colIds)
        {
            if (string.Equals(colId, "file.name", StringComparison.OrdinalIgnoreCase))
            {
                cellMap[colId] = cleanTitle;
            }
            else if (initialCells is not null && initialCells.TryGetValue(colId, out string? val))
            {
                cellMap[colId] = val;
            }
            else
            {
                cellMap[colId] = string.Empty;
            }
        }
        if (initialCells is not null)
        {
            foreach (KeyValuePair<string, string> kv in initialCells)
            {
                cellMap[kv.Key] = kv.Value;
            }
        }

        var row = new BrulionBaseEditableRowModel(
            Path: path,
            Title: cleanTitle.EndsWith(".md", StringComparison.OrdinalIgnoreCase) ? cleanTitle[..^3] : cleanTitle,
            Folder: path.Contains('/') ? path[..path.LastIndexOf('/')] : string.Empty,
            CellsByColumn: cellMap,
            OrderedColumnIds: colIds,
            IsNew: true,
            IsModified: true);

        _allBaseRows.Add(row);
        IsBaseDirty = true;
        BaseErrorMessage = string.Empty;
        BaseNewRowTitle = string.Empty;
        RebuildVisibleBaseRows();
        BaseStatusMessage = Locale switch
        {
            "pl" => $"Dodano wiersz „{row.DisplayTitle}” (niezapisane).",
            "de" => $"Zeile „{row.DisplayTitle}” hinzugefügt (ungespeichert).",
            _ => $"Added row '{row.DisplayTitle}' (unsaved).",
        };
        return true;
    }

    public bool EditBaseCell(int visibleRowIndex, string columnId, string value)
    {
        if (IsAppLocked || visibleRowIndex < 0 || visibleRowIndex >= BaseEditableRows.Count || string.IsNullOrWhiteSpace(columnId))
        {
            return false;
        }
        BrulionBaseColumnModel? colDef = BaseColumns.FirstOrDefault(
            c => string.Equals(c.Id, columnId, StringComparison.OrdinalIgnoreCase));
        if (colDef is { IsFormula: true })
        {
            BaseErrorMessage = Locale switch
            {
                "pl" => $"Kolumna formuły „{colDef.Label}” jest tylko do odczytu.",
                "de" => $"Formelspalte „{colDef.Label}” ist schreibgeschützt.",
                _ => $"Formula column '{colDef.Label}' is read-only.",
            };
            return false;
        }
        if (columnId.StartsWith("file.", StringComparison.OrdinalIgnoreCase))
        {
            BaseErrorMessage = Locale switch
            {
                "pl" => $"Pole systemowe „{columnId}” jest tylko do odczytu.",
                "de" => $"Systemfeld „{columnId}” ist schreibgeschützt.",
                _ => $"System property '{columnId}' is read-only.",
            };
            return false;
        }

        BrulionBaseEditableRowModel target = BaseEditableRows[visibleRowIndex];
        int allIdx = _allBaseRows.FindIndex(r => string.Equals(r.Path, target.Path, StringComparison.Ordinal));
        if (allIdx < 0)
        {
            return false;
        }

        var nextCells = new Dictionary<string, string>(target.CellsByColumn, StringComparer.OrdinalIgnoreCase)
        {
            [columnId] = value ?? string.Empty,
        };
        _allBaseRows[allIdx] = target with { CellsByColumn = nextCells, IsModified = true };
        IsBaseDirty = true;
        BaseErrorMessage = string.Empty;
        RebuildVisibleBaseRows();
        BaseStatusMessage = Locale switch
        {
            "pl" => $"Zmieniono komórkę {columnId} w wierszu „{target.DisplayTitle}” (niezapisane).",
            "de" => $"Zelle {columnId} in Zeile „{target.DisplayTitle}” geändert (ungespeichert).",
            _ => $"Updated {columnId} on '{target.DisplayTitle}' (unsaved).",
        };
        return true;
    }

    public bool DeleteBaseRow(int visibleRowIndex)
    {
        if (IsAppLocked || visibleRowIndex < 0 || visibleRowIndex >= BaseEditableRows.Count)
        {
            return false;
        }
        BrulionBaseEditableRowModel target = BaseEditableRows[visibleRowIndex];
        int allIdx = _allBaseRows.FindIndex(r => string.Equals(r.Path, target.Path, StringComparison.Ordinal));
        if (allIdx < 0)
        {
            return false;
        }
        _allBaseRows.RemoveAt(allIdx);
        if (!target.IsNew)
        {
            _pendingDeletedBaseRows.Add(target);
        }
        IsBaseDirty = true;
        BaseErrorMessage = string.Empty;
        RebuildVisibleBaseRows();
        SelectedBaseRowIndex = -1;
        BaseStatusMessage = Locale switch
        {
            "pl" => $"Usunięto wiersz „{target.DisplayTitle}” (niezapisane).",
            "de" => $"Zeile „{target.DisplayTitle}” entfernt (ungespeichert).",
            _ => $"Deleted row '{target.DisplayTitle}' (unsaved).",
        };
        return true;
    }

    public BrulionRpcResponse SaveActiveBase(string? yamlOverride = null)
    {
        if (IsAppLocked)
        {
            return AppLockedResponse("bases.save");
        }
        if (SelectedBaseResult is null || string.IsNullOrWhiteSpace(SelectedBaseResult.Path))
        {
            BaseErrorMessage = Locale switch
            {
                "pl" => "Nie wybrano pliku bazy do zapisania.",
                "de" => "Keine Datenbankdatei zum Speichern ausgewählt.",
                _ => "No base file selected to save.",
            };
            return new BrulionRpcResponse(
                BrulionStatus.InvalidArgument,
                "{\"code\":\"no_active_base\",\"message\":\"No active base selected.\"}");
        }

        string basePath = SelectedBaseResult.Path;
        string yaml = !string.IsNullOrWhiteSpace(yamlOverride)
            ? yamlOverride
            : BrulionJsonDecoders.BuildBaseYaml(
                SelectedBaseResult.ViewName,
                SelectedBaseResult.ViewType,
                BaseColumns.Count > 0 ? BaseColumns : SelectedBaseResult.Columns,
                BaseSortColumnId,
                BaseSortDescending);

        // 1. Save base definition via bases.save first; never drop dirty state on rejection.
        BrulionRpcResponse saveResp = SaveBaseOverride is not null
            ? SaveBaseOverride(basePath, yaml)
            : Domain.SaveBase(basePath, yaml);
        if (!saveResp.IsOk)
        {
            string errDetail = saveResp.ExtractErrorMessage() ?? saveResp.ExtractErrorCode() ?? saveResp.Status.ToString();
            BaseErrorMessage = Locale switch
            {
                "pl" => $"Nie udało się zapisać bazy ({basePath}): {errDetail}. Zmiany zostały zachowane.",
                "de" => $"Datenbank ({basePath}) konnte nicht gespeichert werden: {errDetail}. Änderungen bleiben erhalten.",
                _ => $"Could not save base ({basePath}): {errDetail}. Changes were kept.",
            };
            StatusMessage = BaseErrorMessage;
            LiveAnnouncementText = BaseErrorMessage;
            return saveResp;
        }

        // 2. Persist newly added rows as notes and modified cell values via bases.saveCells.
        foreach (BrulionBaseEditableRowModel row in _allBaseRows)
        {
            if (row.IsNew)
            {
                string fm = BuildFrontmatterForRow(row);
                BrulionRpcResponse createResp = _session.RpcRaw(
                    "page.create",
                    $"{{\"path\":\"{EscapeJson(row.Path)}\",\"content\":\"{EscapeJson(fm)}\"}}");
                if (!createResp.IsOk)
                {
                    string errDetail = createResp.ExtractErrorMessage() ?? createResp.ExtractErrorCode() ?? createResp.Status.ToString();
                    BaseErrorMessage = Locale switch
                    {
                        "pl" => $"Nie udało się utworzyć wiersza „{row.DisplayTitle}”: {errDetail}.",
                        "de" => $"Zeile „{row.DisplayTitle}” konnte nicht erstellt werden: {errDetail}.",
                        _ => $"Could not create row '{row.DisplayTitle}': {errDetail}.",
                    };
                    StatusMessage = BaseErrorMessage;
                    LiveAnnouncementText = BaseErrorMessage;
                    return createResp;
                }
            }
            else if (row.IsModified)
            {
                foreach (KeyValuePair<string, string> cell in row.CellsByColumn)
                {
                    if (cell.Key.StartsWith("file.", StringComparison.OrdinalIgnoreCase))
                    {
                        continue;
                    }
                    BrulionBaseColumnModel? colDef = BaseColumns.FirstOrDefault(
                        c => string.Equals(c.Id, cell.Key, StringComparison.OrdinalIgnoreCase));
                    if (colDef is { IsFormula: true })
                    {
                        continue;
                    }
                    BrulionRpcResponse cellResp = SaveBaseCellOverride is not null
                        ? SaveBaseCellOverride(row.Path, cell.Key, cell.Value)
                        : Domain.SaveBaseCell(row.Path, cell.Key, cell.Value);
                    if (!cellResp.IsOk)
                    {
                        string errDetail = cellResp.ExtractErrorMessage() ?? cellResp.ExtractErrorCode() ?? cellResp.Status.ToString();
                        BaseErrorMessage = Locale switch
                        {
                            "pl" => $"Nie udało się zapisać komórki {cell.Key} w „{row.DisplayTitle}”: {errDetail}. Zmiany zostały zachowane.",
                            "de" => $"Zelle {cell.Key} in „{row.DisplayTitle}” konnte nicht gespeichert werden: {errDetail}. Änderungen bleiben erhalten.",
                            _ => $"Could not save cell {cell.Key} on '{row.DisplayTitle}': {errDetail}. Changes were kept.",
                        };
                        StatusMessage = BaseErrorMessage;
                        LiveAnnouncementText = BaseErrorMessage;
                        return cellResp;
                    }
                }
            }
        }

        // 3. Persist deletions of existing rows via cleanup.trash (restorable trash); never silently drop failures.
        var trashedPaths = new List<string>(_pendingDeletedBaseRows.Count);
        foreach (BrulionBaseEditableRowModel deleted in _pendingDeletedBaseRows)
        {
            BrulionRpcResponse trashResp = Domain.TrashPage(deleted.Path);
            if (!trashResp.IsOk)
            {
                _pendingDeletedBaseRows.RemoveAll(r => trashedPaths.Contains(r.Path, StringComparer.Ordinal));
                string errDetail = trashResp.ExtractErrorMessage() ?? trashResp.ExtractErrorCode() ?? trashResp.Status.ToString();
                BaseErrorMessage = Locale switch
                {
                    "pl" => $"Nie udało się usunąć wiersza „{deleted.DisplayTitle}”: {errDetail}. Zmiany zostały zachowane.",
                    "de" => $"Zeile „{deleted.DisplayTitle}” konnte nicht gelöscht werden: {errDetail}. Änderungen bleiben erhalten.",
                    _ => $"Could not delete row '{deleted.DisplayTitle}': {errDetail}. Changes were kept.",
                };
                StatusMessage = BaseErrorMessage;
                LiveAnnouncementText = BaseErrorMessage;
                return trashResp;
            }
            trashedPaths.Add(deleted.Path);
            if (string.Equals(deleted.Path, ActivePageId, StringComparison.Ordinal))
            {
                SetCleanEditorState(string.Empty, string.Empty);
            }
        }

        // 4. Re-evaluate base after successful save and clear dirty flags honestly.
        _pendingDeletedBaseRows.Clear();
        IsBaseDirty = false;
        BaseErrorMessage = string.Empty;
        _ = SelectBase(basePath, SelectedBaseResult.ViewName);
        BaseStatusMessage = Locale switch
        {
            "pl" => $"Zapisano bazę {basePath}.",
            "de" => $"Datenbank gespeichert: {basePath}.",
            _ => $"Saved base {basePath}.",
        };
        StatusMessage = BaseStatusMessage;
        LiveAnnouncementText = BaseStatusMessage;
        return saveResp;
    }

    // -------------------------------------------------------------------------
    // Wave 1: Host-wired PDF Page Rendering (fail-closed, zero fake renders)
    // -------------------------------------------------------------------------

    public BrulionRpcResponse RenderPdfPage(
        string path,
        int? page = null,
        int? dpi = null,
        string? pdfBase64 = null)
    {
        if (IsAppLocked)
        {
            return AppLockedResponse("pdf_render_page");
        }
        int targetPage = Math.Max(1, page ?? PdfCurrentPage);
        if (PdfInfo is { PageCount: > 0 } info && targetPage > (int)info.PageCount)
        {
            targetPage = (int)info.PageCount;
        }
        int targetDpi = Math.Clamp(dpi ?? PdfDpi, 36, 300);
        PdfCurrentPage = targetPage;
        PdfDpi = targetDpi;

        string b64 = pdfBase64 ?? string.Empty;
        if (string.IsNullOrWhiteSpace(b64))
        {
            if (!TryReadPdfBase64FromVault(path, out b64, out string readErrCode))
            {
                string errMsg = BrulionJsonDecoders.FormatPdfRenderErrorMessage(readErrCode, string.Empty, Locale);
                var localFail = new BrulionRpcResponse(
                    BrulionStatus.RpcError,
                    $"{{\"code\":\"{EscapeJson(readErrCode)}\",\"error_code\":\"{EscapeJson(readErrCode)}\",\"message\":\"{EscapeJson(errMsg)}\"}}");
                ApplyPdfRenderResult(path, targetPage, targetDpi, localFail);
                return localFail;
            }
        }

        string payload =
            $"{{\"op\":\"pdf_render_page\",\"pdfBase64\":\"{EscapeJson(b64)}\",\"page\":{targetPage},\"dpi\":{targetDpi}}}";
        BrulionRpcResponse resp = CallHostEffect("host_pdf_codec_required", payload);
        ApplyPdfRenderResult(path, targetPage, targetDpi, resp);
        return resp;
    }

    public BrulionRpcResponse PdfPrevPage(string path, string? pdfBase64 = null)
    {
        int next = Math.Max(1, PdfCurrentPage - 1);
        return RenderPdfPage(path, next, PdfDpi, pdfBase64);
    }

    public BrulionRpcResponse PdfNextPage(string path, string? pdfBase64 = null)
    {
        int next = PdfCurrentPage + 1;
        if (PdfInfo is { PageCount: > 0 } info && next > (int)info.PageCount)
        {
            next = (int)info.PageCount;
        }
        return RenderPdfPage(path, next, PdfDpi, pdfBase64);
    }

    public BrulionRpcResponse SetPdfDpi(int dpi, string? path = null, string? pdfBase64 = null)
    {
        PdfDpi = Math.Clamp(dpi, 36, 300);
        string targetPath = !string.IsNullOrWhiteSpace(path) ? path : PdfInfo?.Path ?? string.Empty;
        if (!string.IsNullOrWhiteSpace(targetPath))
        {
            return RenderPdfPage(targetPath, PdfCurrentPage, PdfDpi, pdfBase64);
        }
        return new BrulionRpcResponse(BrulionStatus.Ok, $"{{\"dpi\":{PdfDpi}}}");
    }

    public BrulionRpcResponse PdfZoomIn(string? path = null, string? pdfBase64 = null) =>
        SetPdfDpi(Math.Min(300, PdfDpi + 25), path, pdfBase64);

    public BrulionRpcResponse PdfZoomOut(string? path = null, string? pdfBase64 = null) =>
        SetPdfDpi(Math.Max(36, PdfDpi - 25), path, pdfBase64);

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
                    ApplyLoadedCanvasDoc(readResp.IsOk
                        ? BrulionJsonDecoders.DecodeCanvasDoc(Canvases[0].Path, readResp.Json)
                        : null);
                }
                else
                {
                    ApplyLoadedCanvasDoc(null);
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
                    if (evalResp.IsOk)
                    {
                        LoadEditableBaseFromJson(evalResp.Json);
                    }
                    else
                    {
                        ClearEditableBaseState();
                        BaseErrorMessage = evalResp.ExtractErrorMessage() ?? "Failed to evaluate base.";
                    }
                }
                else
                {
                    SelectedBaseResult = null;
                    ClearEditableBaseState();
                }
                break;
            case BrulionDestinationKind.Graph:
                GraphData = BrulionJsonDecoders.DecodeGraphData(resp.Json);
                GraphViewport.Reset();
                OnPropertyChanged(nameof(GraphZoomLabel));
                OnPropertyChanged(nameof(GraphPanLabel));
                SelectedGraphNodeId = string.Empty;
                ReplaceCollection(GraphLayoutNodes, BrulionCanvasHelpers.ComputeGraphLayout(GraphData));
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
                OnPropertyChanged(nameof(PdfPageLabel));
                break;
            case BrulionDestinationKind.WebViewer:
                WebViewerStatus = BrulionJsonDecoders.DecodeWebViewerStatus(WebViewerUrl, resp);
                break;
            default:
                break;
        }
    }

    private void RebuildOutlineBlocks()
    {
        BrulionParsedDocument doc = BrulionBlockParser.Parse(_editorContent, _collapsedBlockIds);
        ReplaceCollection(OutlineBlocks, doc.Blocks);

        var visible = new List<BrulionBlockNode>(doc.Blocks.Count);
        var clickable = new List<BrulionInlineSpan>();
        for (int i = 0; i < doc.Blocks.Count; i++)
        {
            if (!BrulionBlockParser.IsBlockHiddenByFold(doc.Blocks, i))
            {
                visible.Add(doc.Blocks[i]);
            }
            if (doc.Blocks[i].Kind is not BrulionBlockKind.CodeFence and not BrulionBlockKind.Frontmatter)
            {
                foreach (BrulionInlineSpan span in doc.Blocks[i].InlineSpans)
                {
                    if (span.IsClickable)
                    {
                        clickable.Add(span);
                    }
                }
            }
        }
        ReplaceCollection(VisibleOutlineBlocks, visible);
        ReplaceCollection(NoteClickableSpans, clickable);

        if (_selectedBlockIndex >= OutlineBlocks.Count)
        {
            SelectedBlockIndex = OutlineBlocks.Count - 1;
            SelectedBlockEditText = SelectedBlockIndex >= 0 ? OutlineBlocks[SelectedBlockIndex].Content : string.Empty;
        }
    }

    private string ResolveWikilinkTarget(string normalizedWithExt, string rawTargetNoHash)
    {
        // Exact match first
        string? exact = _rawPages.FirstOrDefault(
            p => string.Equals(p.Replace('\\', '/'), normalizedWithExt, StringComparison.OrdinalIgnoreCase));
        if (exact is not null)
        {
            return exact.Replace('\\', '/');
        }

        // Match by basename without folder (e.g. [[Gdańsk-Żółw]] -> Projekty/Gdańsk-Żółw.md)
        string targetBase = rawTargetNoHash.EndsWith(".md", StringComparison.OrdinalIgnoreCase)
            ? rawTargetNoHash
            : $"{rawTargetNoHash}.md";
        string? byBase = _rawPages.FirstOrDefault(p =>
        {
            string norm = p.Replace('\\', '/');
            int slash = norm.LastIndexOf('/');
            string file = slash >= 0 ? norm[(slash + 1)..] : norm;
            return string.Equals(file, targetBase, StringComparison.OrdinalIgnoreCase);
        });
        return byBase is not null ? byBase.Replace('\\', '/') : normalizedWithExt;
    }

    private void LoadEditableBaseFromJson(string json)
    {
        (IReadOnlyList<BrulionBaseColumnModel> cols, List<BrulionBaseEditableRowModel> rows) =
            BrulionJsonDecoders.DecodeBaseEditableTable(json);
        ReplaceCollection(BaseColumns, cols);
        _allBaseRows = rows;
        _pendingDeletedBaseRows.Clear();
        IsBaseDirty = false;
        BaseErrorMessage = string.Empty;
        if (string.IsNullOrWhiteSpace(SelectedBaseColumnId)
            || !cols.Any(c => string.Equals(c.Id, SelectedBaseColumnId, StringComparison.OrdinalIgnoreCase)))
        {
            BrulionBaseColumnModel? editableCol = cols.FirstOrDefault(
                c => !c.IsFormula && !c.Id.StartsWith("file.", StringComparison.OrdinalIgnoreCase));
            SelectedBaseColumnId = editableCol?.Id ?? cols.FirstOrDefault()?.Id ?? string.Empty;
        }
        SelectedBaseRowIndex = -1;
        BaseCellEditValue = string.Empty;
        RebuildVisibleBaseRows();
    }

    private void ClearEditableBaseState()
    {
        BaseColumns.Clear();
        BaseEditableRows.Clear();
        _allBaseRows = [];
        _pendingDeletedBaseRows.Clear();
        BaseFilterQuery = string.Empty;
        BaseSortColumnId = string.Empty;
        BaseSortDescending = false;
        SelectedBaseRowIndex = -1;
        SelectedBaseColumnId = string.Empty;
        BaseCellEditValue = string.Empty;
        BaseNewRowTitle = string.Empty;
        BaseStatusMessage = string.Empty;
        BaseErrorMessage = string.Empty;
        IsBaseDirty = false;
    }

    private void RebuildVisibleBaseRows()
    {
        IEnumerable<BrulionBaseEditableRowModel> query = _allBaseRows;
        string filter = BaseFilterQuery.Trim();
        if (!string.IsNullOrEmpty(filter))
        {
            query = query.Where(row =>
                row.DisplayTitle.Contains(filter, StringComparison.OrdinalIgnoreCase)
                || row.Path.Contains(filter, StringComparison.OrdinalIgnoreCase)
                || row.Folder.Contains(filter, StringComparison.OrdinalIgnoreCase)
                || row.CellsByColumn.Values.Any(v => v.Contains(filter, StringComparison.OrdinalIgnoreCase)));
        }

        if (!string.IsNullOrWhiteSpace(BaseSortColumnId))
        {
            string sortCol = BaseSortColumnId;
            query = BaseSortDescending
                ? query.OrderByDescending(r => r.GetCellValue(sortCol), StringComparer.OrdinalIgnoreCase)
                : query.OrderBy(r => r.GetCellValue(sortCol), StringComparer.OrdinalIgnoreCase);
        }

        ReplaceCollection(BaseEditableRows, query);
    }

    private static string BuildFrontmatterForRow(BrulionBaseEditableRowModel row)
    {
        var props = row.CellsByColumn
            .Where(kv => !kv.Key.StartsWith("file.", StringComparison.OrdinalIgnoreCase) && !string.IsNullOrWhiteSpace(kv.Value))
            .ToList();
        var sb = new StringBuilder();
        if (props.Count > 0)
        {
            sb.Append("---\n");
            foreach (KeyValuePair<string, string> kv in props)
            {
                sb.Append(kv.Key).Append(": ").Append(kv.Value.Replace("\r", string.Empty).Replace("\n", " ")).Append('\n');
            }
            sb.Append("---\n");
        }
        sb.Append("# ").Append(row.DisplayTitle).Append('\n');
        return sb.ToString();
    }

    private bool TryReadPdfBase64FromVault(string path, out string base64, out string errorCode)
    {
        base64 = string.Empty;
        errorCode = string.Empty;
        if (string.IsNullOrWhiteSpace(path))
        {
            errorCode = "pdf_invalid_path";
            return false;
        }
        if (string.IsNullOrWhiteSpace(ActiveVaultPath))
        {
            errorCode = "pdf_not_found";
            return false;
        }
        string rel;
        try
        {
            rel = NormalizeNotePath(path);
        }
        catch (ArgumentException)
        {
            errorCode = "pdf_invalid_path";
            return false;
        }
        try
        {
            string rootFull = System.IO.Path.GetFullPath(ActiveVaultPath);
            string rootPrefix = rootFull.EndsWith(System.IO.Path.DirectorySeparatorChar)
                ? rootFull
                : rootFull + System.IO.Path.DirectorySeparatorChar;
            string candidate = System.IO.Path.GetFullPath(System.IO.Path.Combine(rootFull, rel));
            if (!candidate.StartsWith(rootPrefix, StringComparison.Ordinal))
            {
                errorCode = "pdf_invalid_path";
                return false;
            }
            if (!System.IO.File.Exists(candidate))
            {
                errorCode = "pdf_not_found";
                return false;
            }
            byte[] bytes = System.IO.File.ReadAllBytes(candidate);
            if (bytes.Length < 5 || bytes[0] != (byte)'%' || bytes[1] != (byte)'P' || bytes[2] != (byte)'D' || bytes[3] != (byte)'F' || bytes[4] != (byte)'-')
            {
                errorCode = "invalid_pdf";
                return false;
            }
            base64 = Convert.ToBase64String(bytes);
            return true;
        }
        catch (Exception)
        {
            errorCode = "pdf_not_found";
            return false;
        }
    }

    private void ApplyPdfRenderResult(string path, int page, int dpi, BrulionRpcResponse resp)
    {
        BrulionPdfRenderedPageModel model = BrulionJsonDecoders.DecodePdfRenderedPage(path, page, dpi, resp, Locale);
        if (model.IsSuccess)
        {
            PdfRenderedPage = model;
            PdfRenderHasError = false;
            PdfRenderErrorCode = string.Empty;
            PdfRenderStatusMessage = model.StatusMessage;
            StatusMessage = model.StatusMessage;
            LiveAnnouncementText = model.StatusMessage;
        }
        else
        {
            // Never retain stale rendered bitmap bytes on failure!
            PdfRenderedPage = null;
            PdfRenderHasError = true;
            PdfRenderErrorCode = model.ErrorCode;
            PdfRenderStatusMessage = model.StatusMessage;
            StatusMessage = model.StatusMessage;
            LiveAnnouncementText = model.StatusMessage;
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

    /// <summary>Internal test hook allowing unit verification of Wave 2 App Lock scrubbing without weakening fail-closed LockApp().</summary>
    internal void ScrubTypedDomainStateForTest() => ScrubTypedDomainState();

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
        _collapsedBlockIds.Clear();
        OutlineBlocks.Clear();
        VisibleOutlineBlocks.Clear();
        NoteClickableSpans.Clear();
        SelectedBlockIndex = -1;
        SelectedBlockEditText = string.Empty;
        ClearEditableBaseState();
        PdfCurrentPage = 1;
        PdfRenderedPage = null;
        PdfRenderHasError = false;
        PdfRenderErrorCode = string.Empty;
        PdfRenderStatusMessage = string.Empty;
        // Wave 2 App Lock scrub
        CanvasNodes.Clear();
        CanvasEdges.Clear();
        CanvasViewport.Reset();
        OnPropertyChanged(nameof(CanvasZoomLabel));
        OnPropertyChanged(nameof(CanvasPanLabel));
        SelectedCanvasNodeId = string.Empty;
        IsCanvasDirty = false;
        CanvasStatusMessage = string.Empty;
        CanvasErrorMessage = string.Empty;
        GraphLayoutNodes.Clear();
        GraphViewport.Reset();
        OnPropertyChanged(nameof(GraphZoomLabel));
        OnPropertyChanged(nameof(GraphPanLabel));
        SelectedGraphNodeId = string.Empty;
        ExtensionViewNodes.Clear();
        ActiveExtensionViewExtId = string.Empty;
        ActiveExtensionViewId = string.Empty;
        ExtensionViewTitle = string.Empty;
        ExtensionViewStatusMessage = string.Empty;
        ExtensionViewErrorMessage = string.Empty;
        _extensionViewInputs.Clear();
        _extensionViewToggles.Clear();
        DrawingBoard.Reset();
        CodeDiffFiles.Clear();
        CodeDiffLines.Clear();
        SelectedCodeDiffFile = null;
        CodeDiffStatusMessage = string.Empty;
        CodeDiffErrorMessage = string.Empty;
        PtySessionId = string.Empty;
        PtyState = BrulionPtySessionState.Closed;
        PtyInputText = string.Empty;
        PtyOutputLines.Clear();
        PtyStatusMessage = string.Empty;
        PtyErrorMessage = string.Empty;
        PtyHasError = false;
        _ptyNextSeq = 1;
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
        RebuildOutlineBlocks();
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
