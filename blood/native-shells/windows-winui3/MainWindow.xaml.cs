using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Runtime.InteropServices.WindowsRuntime;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Data;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Microsoft.UI.Xaml.Shapes;
using Windows.Foundation;
using Windows.Storage.Streams;
using Windows.System;
using Windows.UI;

namespace Brulion.WinUI;

public sealed class BrulionBoolToVisibilityConverter : IValueConverter
{
    public object Convert(object value, Type targetType, object parameter, string language) =>
        value is true ? Visibility.Visible : Visibility.Collapsed;

    public object ConvertBack(object value, Type targetType, object parameter, string language) =>
        value is Visibility.Visible;
}

public sealed partial class MainWindow : Window
{
    private ContentDialog? _activeDialog;
    private bool _initialized;
    private string _renderedPdfPngCache = string.Empty;

    public BrulionViewModel ViewModel { get; }

    public MainWindow()
    {
        ViewModel = BrulionViewModel.CreateHybridInMemory(BrulionPlatform.Windows);
        ViewModel.CreateVault("/brulion-winui3");
        ViewModel.CreatePage(
            "Welcome.md",
            "# Brulion WinUI 3\n\n- [ ] Verify Nocny 2 design tokens\n- [ ] Keep E2EE delegated to audited Rust FFI\n");
        _ = ViewModel.VerifyCryptoTcb();
        _ = ViewModel.PollEvents();

        InitializeComponent();
        _initialized = true;
        ApplyThemeBrushes();
        ApplyLocalizedUiAndAccessibility();
        SyncActiveDestinationView();
        SyncStatusBanners();
        SyncAppLockOverlay();

        AppWindow.Closing += MainWindow_Closing;
        Closed += MainWindow_Closed;
    }

    private void MainWindow_Closing(AppWindow sender, AppWindowClosingEventArgs args)
    {
        BrulionRpcResponse closeDecision = ViewModel.RequestQuitWithGuard(forceDiscard: false);
        if (BrulionTrayAndQuitCoordinator.IsCloseConfirmationRequired(closeDecision))
        {
            args.Cancel = true;
            FailClosedInfoBar.IsOpen = true;
            FailClosedInfoBar.Title = ViewModel.LocalizedString("unsaved.title");
            FailClosedInfoBar.Message = ViewModel.LocalizedString("unsaved.quit_body");
        }
    }

    private void MainWindow_Closed(object sender, WindowEventArgs args)
    {
        _ = ViewModel.TrayAndQuit.ReleaseWindow("main");
        ViewModel.Dispose();
    }

    private void ApplyThemeBrushes()
    {
        bool dark = ViewModel.IsDarkTheme;
        RootGrid.RequestedTheme = dark ? ElementTheme.Dark : ElementTheme.Light;
        var bg = BrushFromHex(ViewModel.SurfaceBackgroundHex);
        var rail = BrushFromHex(ViewModel.RailBackgroundHex);
        var pane = BrushFromHex(ViewModel.PaneBackgroundHex);
        var fg = BrushFromHex(ViewModel.ForegroundHex);
        var accent = BrushFromHex(ViewModel.AccentHex);

        RootGrid.Background = bg;
        WorkspaceGrid.Background = bg;
        GroundPane.Background = bg;
        EditorBox.Background = bg;
        EditorBox.Foreground = fg;
        NavView.Background = rail;
        StatusBarGrid.Background = rail;
        SidebarPane.Background = pane;
        PageTreeList.Background = pane;
        InspectorPane.Background = pane;
        SettingsSectionList.Background = pane;
        AppLockCoverOverlay.Background = bg;
        SaveButton.Background = accent;
        SaveButton.Foreground = dark ? BrushFromHex("#1a0703") : BrushFromHex("#ffffff");
        AppLockUnlockButton.Background = accent;
        AppLockUnlockButton.Foreground = dark ? BrushFromHex("#1a0703") : BrushFromHex("#ffffff");
        OutlinerPanel.Background = bg;
        OutlinerBlocksList.Background = pane;
        OutlinerLinksList.Background = pane;
        OutlinerApplyEditButton.Background = accent;
        OutlinerApplyEditButton.Foreground = dark ? BrushFromHex("#1a0703") : BrushFromHex("#ffffff");
        BasesSaveButton.Background = accent;
        BasesSaveButton.Foreground = dark ? BrushFromHex("#1a0703") : BrushFromHex("#ffffff");
        PdfRenderButton.Background = accent;
        PdfRenderButton.Foreground = dark ? BrushFromHex("#1a0703") : BrushFromHex("#ffffff");
    }

    private static SolidColorBrush BrushFromHex(string hex)
    {
        string clean = hex.TrimStart('#');
        if (clean.Length == 6
            && byte.TryParse(clean[0..2], NumberStyles.HexNumber, CultureInfo.InvariantCulture, out byte r)
            && byte.TryParse(clean[2..4], NumberStyles.HexNumber, CultureInfo.InvariantCulture, out byte g)
            && byte.TryParse(clean[4..6], NumberStyles.HexNumber, CultureInfo.InvariantCulture, out byte b))
        {
            return new SolidColorBrush(Color.FromArgb(255, r, g, b));
        }
        return new SolidColorBrush(Color.FromArgb(255, 0, 0, 0));
    }

    private void SyncStatusBanners()
    {
        FailClosedInfoBar.IsOpen = !string.IsNullOrEmpty(ViewModel.LastFailClosedNotice);
        StatusAnnouncementInfoBar.IsOpen = !string.IsNullOrEmpty(ViewModel.LiveAnnouncementText);
    }

    private void SyncActiveDestinationView()
    {
        BrulionDestinationKind kind = ViewModel.ActiveDestinationKind;
        PanelEditor.Visibility = kind is BrulionDestinationKind.Page or BrulionDestinationKind.Journal
            ? Visibility.Visible
            : Visibility.Collapsed;
        PanelAllPages.Visibility = kind == BrulionDestinationKind.AllPages ? Visibility.Visible : Visibility.Collapsed;
        PanelSearch.Visibility = kind == BrulionDestinationKind.Search ? Visibility.Visible : Visibility.Collapsed;
        PanelTags.Visibility = kind == BrulionDestinationKind.Tags ? Visibility.Visible : Visibility.Collapsed;
        PanelCalendar.Visibility = kind == BrulionDestinationKind.Calendar ? Visibility.Visible : Visibility.Collapsed;
        PanelTasks.Visibility = kind == BrulionDestinationKind.Tasks ? Visibility.Visible : Visibility.Collapsed;
        PanelFlashcards.Visibility = kind == BrulionDestinationKind.Flashcards ? Visibility.Visible : Visibility.Collapsed;
        PanelHabits.Visibility = kind == BrulionDestinationKind.Habits ? Visibility.Visible : Visibility.Collapsed;
        PanelGym.Visibility = kind == BrulionDestinationKind.Gym ? Visibility.Visible : Visibility.Collapsed;
        PanelBases.Visibility = kind == BrulionDestinationKind.Bases ? Visibility.Visible : Visibility.Collapsed;
        PanelCanvas.Visibility = kind == BrulionDestinationKind.Canvas ? Visibility.Visible : Visibility.Collapsed;
        PanelGraph.Visibility = kind == BrulionDestinationKind.Graph ? Visibility.Visible : Visibility.Collapsed;
        PanelAttachments.Visibility = kind == BrulionDestinationKind.Attachments ? Visibility.Visible : Visibility.Collapsed;
        PanelAgents.Visibility = kind == BrulionDestinationKind.Agents ? Visibility.Visible : Visibility.Collapsed;
        PanelProjects.Visibility = kind == BrulionDestinationKind.Projects ? Visibility.Visible : Visibility.Collapsed;
        PanelExtensions.Visibility = kind == BrulionDestinationKind.Extensions ? Visibility.Visible : Visibility.Collapsed;
        PanelExtension.Visibility = kind == BrulionDestinationKind.Extension ? Visibility.Visible : Visibility.Collapsed;
        PanelPdf.Visibility = kind == BrulionDestinationKind.Pdf ? Visibility.Visible : Visibility.Collapsed;
        PanelWebViewer.Visibility = kind == BrulionDestinationKind.WebViewer ? Visibility.Visible : Visibility.Collapsed;
        PanelSettingsOverview.Visibility = kind == BrulionDestinationKind.Settings ? Visibility.Visible : Visibility.Collapsed;

        SyncEditorModeView();
        SyncDomainPanelDetails();
    }

    private void SyncEditorModeView()
    {
        bool outliner = ViewModel.IsOutlinerMode;
        EditorBox.Visibility = outliner ? Visibility.Collapsed : Visibility.Visible;
        OutlinerPanel.Visibility = outliner ? Visibility.Visible : Visibility.Collapsed;
        EditorModeToggleButton.Content = outliner
            ? LocText("Source mode", "Tryb źródła", "Quellmodus")
            : LocText("Outliner mode", "Tryb konspektu", "Gliederungsmodus");
    }

    private void SyncDomainPanelDetails()
    {
        // Flashcards
        BrulionFlashcardModel? card = ViewModel.CurrentFlashcard;
        if (card is null)
        {
            FlashcardMetaText.Text = ViewModel.Locale switch
            {
                "pl" => "Brak fiszek do powtórki.",
                "de" => "Keine fälligen Lernkarten.",
                _ => "No due flashcards.",
            };
            FlashcardQuestionText.Text = string.Empty;
            FlashcardAnswerText.Text = string.Empty;
            FlashcardAnswerText.Visibility = Visibility.Collapsed;
        }
        else
        {
            FlashcardMetaText.Text = card.MetaLine;
            FlashcardQuestionText.Text = card.Question;
            FlashcardAnswerText.Text = card.Answer;
            FlashcardAnswerText.Visibility = ViewModel.IsFlashcardAnswerRevealed
                ? Visibility.Visible
                : Visibility.Collapsed;
        }

        // Gym
        GymHeadlineText.Text = ViewModel.GymSummary.HeadlineStats;
        GymPrsList.ItemsSource = ViewModel.GymSummary.PersonalRecords;
        GymVolumeList.ItemsSource = ViewModel.GymSummary.MuscleVolume;

        // Bases (editable table)
        if (ViewModel.SelectedBaseResult is BrulionBaseResultModel baseRes)
        {
            string dirtySuffix = ViewModel.IsBaseDirty
                ? LocText(" · unsaved changes", " · niezapisane zmiany", " · ungespeicherte Änderungen")
                : string.Empty;
            BasesHeaderSummaryText.Text = (string.IsNullOrWhiteSpace(baseRes.Notice)
                ? baseRes.HeaderSummary
                : $"{baseRes.HeaderSummary} — {baseRes.Notice}") + dirtySuffix;
            var colIds = ViewModel.BaseColumns.Select(c => c.Id).Where(id => !string.IsNullOrWhiteSpace(id)).ToList();
            BasesSortColumnCombo.ItemsSource = colIds;
            BasesCellColumnCombo.ItemsSource = colIds;
            if (!string.IsNullOrWhiteSpace(ViewModel.SelectedBaseColumnId) && colIds.Contains(ViewModel.SelectedBaseColumnId))
            {
                BasesCellColumnCombo.SelectedItem = ViewModel.SelectedBaseColumnId;
            }
            if (!string.IsNullOrWhiteSpace(ViewModel.BaseSortColumnId) && colIds.Contains(ViewModel.BaseSortColumnId))
            {
                BasesSortColumnCombo.SelectedItem = ViewModel.BaseSortColumnId;
            }
        }
        else
        {
            BasesHeaderSummaryText.Text = ViewModel.Bases.Count == 0
                ? LocText("No database files found.", "Nie znaleziono plików baz danych.", "Keine Datenbankdateien gefunden.")
                : LocText("Select a database.", "Wybierz bazę danych.", "Datenbank auswählen.");
            BasesSortColumnCombo.ItemsSource = null;
            BasesCellColumnCombo.ItemsSource = null;
        }
        BasesErrorInfoBar.IsOpen = !string.IsNullOrEmpty(ViewModel.BaseErrorMessage);

        // Canvas
        if (ViewModel.SelectedCanvas is BrulionCanvasDocModel canvasDoc)
        {
            CanvasSummaryText.Text = $"{canvasDoc.Path} · {canvasDoc.Summary}";
            CanvasNodesList.ItemsSource = canvasDoc.Nodes;
            CanvasEdgesList.ItemsSource = canvasDoc.Edges;
        }
        else
        {
            CanvasSummaryText.Text = ViewModel.Canvases.Count == 0 ? "No canvas boards found." : "Select a canvas board.";
            CanvasNodesList.ItemsSource = null;
            CanvasEdgesList.ItemsSource = null;
        }

        // Graph
        GraphSummaryText.Text = ViewModel.GraphData.Summary;
        GraphNodesList.ItemsSource = ViewModel.GraphData.Nodes;
        GraphEdgesList.ItemsSource = ViewModel.GraphData.Edges;

        // Agents
        AgentTurnsList.ItemsSource = ViewModel.SelectedAgentThread?.Turns;

        // PDF
        if (ViewModel.PdfInfo is BrulionPdfInfoModel pdf)
        {
            PdfTitleText.Text = pdf.Title;
            PdfSummaryText.Text = pdf.Summary;
            if (string.IsNullOrWhiteSpace(PdfPathBox.Text))
            {
                PdfPathBox.Text = pdf.Path;
            }
        }
        else
        {
            PdfTitleText.Text = string.Empty;
            PdfSummaryText.Text = string.Empty;
        }
        PdfRenderStatusInfoBar.IsOpen = !string.IsNullOrEmpty(ViewModel.PdfRenderStatusMessage);
        PdfRenderStatusInfoBar.Severity = ViewModel.PdfRenderHasError
            ? InfoBarSeverity.Warning
            : InfoBarSeverity.Success;
        SyncPdfRenderedSurface();

        // Web viewer
        if (ViewModel.WebViewerStatus is BrulionWebViewerStatusModel wv)
        {
            WebViewerStatusTitleText.Text = wv.IsAllowed ? "HTTPS allowed" : "External media boundary";
            WebViewerStatusMessageText.Text = wv.StatusMessage;
        }
        else
        {
            WebViewerStatusMessageText.Text = string.Empty;
        }
    }

    private async void SyncPdfRenderedSurface()
    {
        BrulionPdfRenderedPageModel? rendered = ViewModel.PdfRenderedPage;
        if (rendered is null || !rendered.IsSuccess || string.IsNullOrWhiteSpace(rendered.PngBase64))
        {
            _renderedPdfPngCache = string.Empty;
            PdfRenderImage.Source = null;
            return;
        }
        if (string.Equals(_renderedPdfPngCache, rendered.PngBase64, StringComparison.Ordinal))
        {
            return;
        }
        try
        {
            byte[] pngBytes = Convert.FromBase64String(rendered.PngBase64);
            using var stream = new InMemoryRandomAccessStream();
            _ = await stream.WriteAsync(pngBytes.AsBuffer());
            stream.Seek(0);
            var bitmap = new BitmapImage();
            await bitmap.SetSourceAsync(stream);
            _renderedPdfPngCache = rendered.PngBase64;
            PdfRenderImage.Source = bitmap;
        }
        catch (Exception)
        {
            _renderedPdfPngCache = string.Empty;
            PdfRenderImage.Source = null;
        }
    }

    private void SyncAppLockOverlay()
    {
        bool locked = ViewModel.IsAppLocked;
        AppLockCoverOverlay.Visibility = locked ? Visibility.Visible : Visibility.Collapsed;
        NavView.Visibility = locked ? Visibility.Collapsed : Visibility.Visible;
        if (locked)
        {
            AppLockPinBox.Password = string.Empty;
            NewTaskBox.Text = string.Empty;
            NewHabitBox.Text = string.Empty;
            AgentPromptBox.Text = string.Empty;
            PdfPathBox.Text = string.Empty;
            OutlinerEditBox.Text = string.Empty;
            BasesFilterBox.Text = string.Empty;
            BasesNewRowBox.Text = string.Empty;
            BasesCellValueBox.Text = string.Empty;
            BasesErrorInfoBar.IsOpen = false;
            PdfRenderStatusInfoBar.IsOpen = false;
            _renderedPdfPngCache = string.Empty;
            PdfRenderImage.Source = null;
            SyncDomainPanelDetails();
            AppLockBanner.Title = ViewModel.LocalizedString("lock.app_locked_title");
            _ = AppLockPinBox.Focus(FocusState.Programmatic);
        }
        else
        {
            AppLockPinBox.Password = string.Empty;
            RestoreFocusToTarget(ViewModel.FocusTargetAutomationId);
        }
    }

    private void RestoreFocusToTarget(string automationId)
    {
        Control? target = automationId switch
        {
            "lock.pinInput" => AppLockPinBox,
            "pane.searchBox" => SearchBox,
            "settings.sectionList" => SettingsSectionList,
            "action.save" => SaveButton,
            "action.newNote" => NewNoteButton,
            "action.lockNow" => LockNowButton,
            "aux.start" => AuxStartButton,
            "aux.intro" => AuxIntroButton,
            "aux.drawing" => AuxDrawingButton,
            "aux.scan" => AuxScanButton,
            "aux.backups" => AuxBackupsButton,
            "aux.logs" => AuxLogsButton,
            "outliner.list" => OutlinerBlocksList,
            _ => EditorBox,
        };
        if (target is not null && target.Visibility == Visibility.Visible)
        {
            _ = target.Focus(FocusState.Programmatic);
        }
    }

    private void ApplyLocalizedUiAndAccessibility()
    {
        ApplyControlAccessibility(RootGrid, "shell.root");
        ApplyControlAccessibility(NavView, "shell.nav");
        ApplyControlAccessibility(StatusBarGrid, "shell.statusBar");
        ApplyControlAccessibility(StatusDestinationText, "status.destination");
        ApplyControlAccessibility(StatusMessageText, "status.message");
        ApplyControlAccessibility(PageTreeList, "pane.pageTree");
        ApplyControlAccessibility(SettingsSectionList, "settings.sectionList");
        ApplyControlAccessibility(AppLockCoverOverlay, "overlay.appLock");
        ApplyControlAccessibility(AppLockErrorText, "lock.errorStatus");

        CryptoTcbInfoBar.Title = ViewModel.GetControlLabel("banner.cryptoTcb");
        ApplyControlAccessibility(CryptoTcbInfoBar, "banner.cryptoTcb");
        AutomationProperties.SetLiveSetting(CryptoTcbInfoBar, AutomationLiveSetting.Polite);

        FailClosedInfoBar.Title = ViewModel.GetControlLabel("banner.failClosed");
        ApplyControlAccessibility(FailClosedInfoBar, "banner.failClosed");
        AutomationProperties.SetLiveSetting(FailClosedInfoBar, AutomationLiveSetting.Assertive);

        StatusAnnouncementInfoBar.Title = ViewModel.GetControlLabel("banner.statusAnnouncement");
        ApplyControlAccessibility(StatusAnnouncementInfoBar, "banner.statusAnnouncement");
        AutomationProperties.SetLiveSetting(StatusAnnouncementInfoBar, AutomationLiveSetting.Polite);

        AppLockBanner.Title = ViewModel.LocalizedString("lock.app_locked_title");
        ApplyControlAccessibility(AppLockBanner, "banner.appLock");
        AutomationProperties.SetLiveSetting(AppLockBanner, AutomationLiveSetting.Assertive);

        SearchBoxLabel.Text = ViewModel.LocalizedString("common.search");
        SearchBox.PlaceholderText = ViewModel.GetControlLabel("pane.searchBox");
        ApplyControlAccessibility(SearchBox, "pane.searchBox");

        EditorHeaderText.Text = ViewModel.GetControlLabel("editor.body");
        ApplyControlAccessibility(EditorBox, "editor.body");
        SyncEditorModeView();
        ApplyControlAccessibility(EditorModeToggleButton, "editor.modeToggle");
        ApplyControlAccessibility(OutlinerBlocksList, "outliner.list");
        OutlinerEditBox.PlaceholderText = ViewModel.GetControlLabel("outliner.blockEditInput");
        ApplyControlAccessibility(OutlinerEditBox, "outliner.blockEditInput");
        OutlinerApplyEditButton.Content = ViewModel.GetControlLabel("outliner.applyEditButton");
        ApplyControlAccessibility(OutlinerApplyEditButton, "outliner.applyEditButton");
        OutlinerIndentButton.Content = ViewModel.GetControlLabel("outliner.indentButton");
        ApplyControlAccessibility(OutlinerIndentButton, "outliner.indentButton");
        OutlinerOutdentButton.Content = ViewModel.GetControlLabel("outliner.outdentButton");
        ApplyControlAccessibility(OutlinerOutdentButton, "outliner.outdentButton");
        OutlinerMoveUpButton.Content = ViewModel.GetControlLabel("outliner.moveUpButton");
        ApplyControlAccessibility(OutlinerMoveUpButton, "outliner.moveUpButton");
        OutlinerMoveDownButton.Content = ViewModel.GetControlLabel("outliner.moveDownButton");
        ApplyControlAccessibility(OutlinerMoveDownButton, "outliner.moveDownButton");
        OutlinerFoldButton.Content = ViewModel.GetControlLabel("outliner.foldButton");
        ApplyControlAccessibility(OutlinerFoldButton, "outliner.foldButton");
        OutlinerInsertButton.Content = ViewModel.GetControlLabel("outliner.insertButton");
        ApplyControlAccessibility(OutlinerInsertButton, "outliner.insertButton");
        OutlinerDeleteButton.Content = ViewModel.GetControlLabel("outliner.deleteButton");
        ApplyControlAccessibility(OutlinerDeleteButton, "outliner.deleteButton");
        OutlinerLinksHeaderText.Text = ViewModel.GetControlLabel("outliner.linksList");
        ApplyControlAccessibility(OutlinerLinksList, "outliner.linksList");

        // Editable Bases controls
        BasesErrorInfoBar.Title = ViewModel.GetControlLabel("bases.errorBanner");
        ApplyControlAccessibility(BasesErrorInfoBar, "bases.errorBanner");
        AutomationProperties.SetLiveSetting(BasesErrorInfoBar, AutomationLiveSetting.Assertive);
        BasesFilterBox.PlaceholderText = ViewModel.GetControlLabel("bases.filterInput");
        ApplyControlAccessibility(BasesFilterBox, "bases.filterInput");
        ApplyControlAccessibility(BasesSortColumnCombo, "bases.sortColumnPicker");
        BasesSortDirButton.Content = ViewModel.GetControlLabel("bases.sortDirButton");
        ApplyControlAccessibility(BasesSortDirButton, "bases.sortDirButton");
        BasesNewRowBox.PlaceholderText = ViewModel.GetControlLabel("bases.newRowInput");
        ApplyControlAccessibility(BasesNewRowBox, "bases.newRowInput");
        BasesAddRowButton.Content = ViewModel.GetControlLabel("bases.addRowButton");
        ApplyControlAccessibility(BasesAddRowButton, "bases.addRowButton");
        ApplyControlAccessibility(BasesCellColumnCombo, "bases.cellColumnPicker");
        BasesCellValueBox.PlaceholderText = ViewModel.GetControlLabel("bases.cellValueInput");
        ApplyControlAccessibility(BasesCellValueBox, "bases.cellValueInput");
        BasesApplyCellButton.Content = ViewModel.GetControlLabel("bases.applyCellButton");
        ApplyControlAccessibility(BasesApplyCellButton, "bases.applyCellButton");
        BasesDeleteRowButton.Content = ViewModel.GetControlLabel("bases.deleteRowButton");
        ApplyControlAccessibility(BasesDeleteRowButton, "bases.deleteRowButton");
        BasesSaveButton.Content = ViewModel.GetControlLabel("bases.saveButton");
        ApplyControlAccessibility(BasesSaveButton, "bases.saveButton");

        // Host-wired PDF render controls
        PdfPrevPageButton.Content = ViewModel.GetControlLabel("pdf.prevPageButton");
        ApplyControlAccessibility(PdfPrevPageButton, "pdf.prevPageButton");
        PdfNextPageButton.Content = ViewModel.GetControlLabel("pdf.nextPageButton");
        ApplyControlAccessibility(PdfNextPageButton, "pdf.nextPageButton");
        PdfZoomOutButton.Content = ViewModel.GetControlLabel("pdf.zoomOutButton");
        ApplyControlAccessibility(PdfZoomOutButton, "pdf.zoomOutButton");
        PdfZoomInButton.Content = ViewModel.GetControlLabel("pdf.zoomInButton");
        ApplyControlAccessibility(PdfZoomInButton, "pdf.zoomInButton");
        PdfRenderButton.Content = ViewModel.GetControlLabel("pdf.renderButton");
        ApplyControlAccessibility(PdfRenderButton, "pdf.renderButton");
        PdfRenderStatusInfoBar.Title = ViewModel.GetControlLabel("pdf.renderStatus");
        ApplyControlAccessibility(PdfRenderStatusInfoBar, "pdf.renderStatus");
        AutomationProperties.SetLiveSetting(PdfRenderStatusInfoBar, AutomationLiveSetting.Polite);
        ApplyControlAccessibility(PdfRenderImage, "pdf.renderSurface");

        SaveButton.Content = ViewModel.GetControlLabel("action.save");
        ApplyControlAccessibility(SaveButton, "action.save");
        NewNoteButton.Content = ViewModel.GetControlLabel("action.newNote");
        ApplyControlAccessibility(NewNoteButton, "action.newNote");
        JournalButton.Content = ViewModel.GetControlLabel("action.journalToday");
        ApplyControlAccessibility(JournalButton, "action.journalToday");
        FocusModeButton.Content = ViewModel.GetControlLabel("action.focusMode");
        ApplyControlAccessibility(FocusModeButton, "action.focusMode");
        ThemeButton.Content = ViewModel.GetControlLabel("action.toggleTheme");
        ApplyControlAccessibility(ThemeButton, "action.toggleTheme");
        LockNowButton.Content = ViewModel.GetControlLabel("action.lockNow");
        ApplyControlAccessibility(LockNowButton, "action.lockNow");
        ApplyControlAccessibility(LocaleCombo, "action.localePicker");

        CloseToTrayToggle.Header = ViewModel.GetControlLabel("settings.closeToTrayToggle");
        ApplyControlAccessibility(CloseToTrayToggle, "settings.closeToTrayToggle");

        AppLockPinLabel.Text = ViewModel.LocalizedString("lock.app_locked_body");
        AppLockPinBox.PlaceholderText = ViewModel.GetControlLabel("lock.pinInput");
        ApplyControlAccessibility(AppLockPinBox, "lock.pinInput");
        AppLockUnlockButton.Content = ViewModel.LocalizedString("lock.unlock_button");
        ApplyControlAccessibility(AppLockUnlockButton, "lock.unlockButton");

        SettingsHeaderText.Text = ViewModel.GetControlLabel("settings.sectionList");
        PagesHeaderText.Text = ViewModel.GetControlLabel("pane.pageTree");

        // Localized domain headings
        AllPagesTitleText.Text = ViewModel.GetDestinationLabel(BrulionDestinationKind.AllPages);
        SearchViewTitleText.Text = ViewModel.GetDestinationLabel(BrulionDestinationKind.Search);
        TagsViewTitleText.Text = ViewModel.GetDestinationLabel(BrulionDestinationKind.Tags);
        CalendarViewTitleText.Text = ViewModel.GetDestinationLabel(BrulionDestinationKind.Calendar);
        TasksViewTitleText.Text = ViewModel.GetDestinationLabel(BrulionDestinationKind.Tasks);
        FlashcardsViewTitleText.Text = ViewModel.GetDestinationLabel(BrulionDestinationKind.Flashcards);
        HabitsViewTitleText.Text = ViewModel.GetDestinationLabel(BrulionDestinationKind.Habits);
        GymViewTitleText.Text = ViewModel.GetDestinationLabel(BrulionDestinationKind.Gym);
        BasesViewTitleText.Text = ViewModel.GetDestinationLabel(BrulionDestinationKind.Bases);
        CanvasViewTitleText.Text = ViewModel.GetDestinationLabel(BrulionDestinationKind.Canvas);
        GraphViewTitleText.Text = ViewModel.GetDestinationLabel(BrulionDestinationKind.Graph);
        AttachmentsViewTitleText.Text = ViewModel.GetDestinationLabel(BrulionDestinationKind.Attachments);
        AgentsViewTitleText.Text = ViewModel.GetDestinationLabel(BrulionDestinationKind.Agents);
        ProjectsViewTitleText.Text = ViewModel.GetDestinationLabel(BrulionDestinationKind.Projects);
        ExtensionsViewTitleText.Text = ViewModel.GetDestinationLabel(BrulionDestinationKind.Extensions);
        ExtensionViewTitleText.Text = ViewModel.GetDestinationLabel(BrulionDestinationKind.Extension);
        PdfViewTitleText.Text = ViewModel.GetDestinationLabel(BrulionDestinationKind.Pdf);
        WebViewerTitleText.Text = ViewModel.GetDestinationLabel(BrulionDestinationKind.WebViewer);
        SettingsOverviewTitleText.Text = ViewModel.GetDestinationLabel(BrulionDestinationKind.Settings);
        TasksHeaderText.Text = ViewModel.GetDestinationLabel(BrulionDestinationKind.Tasks);
        EventsHeaderText.Text = ViewModel.Locale switch
        {
            "pl" => "Zdarzenia",
            "de" => "Ereignisse",
            _ => "Events",
        };
        AuxHeaderText.Text = ViewModel.Locale switch
        {
            "pl" => "Narzędzia i okna",
            "de" => "Werkzeuge & Dialoge",
            _ => "Tools & dialogs",
        };

        foreach (object item in NavView.MenuItems)
        {
            ApplyDestinationItemLocalization(item as NavigationViewItem);
        }
        foreach (object item in NavView.FooterMenuItems)
        {
            ApplyDestinationItemLocalization(item as NavigationViewItem);
        }

        ApplyAuxiliaryButtonLocalization(AuxStartButton, BrulionAuxiliaryView.StartView);
        ApplyAuxiliaryButtonLocalization(AuxIntroButton, BrulionAuxiliaryView.IntroView);
        ApplyAuxiliaryButtonLocalization(AuxDrawingButton, BrulionAuxiliaryView.DrawingBoard);
        ApplyAuxiliaryButtonLocalization(AuxScanButton, BrulionAuxiliaryView.ScanView);
        ApplyAuxiliaryButtonLocalization(AuxBackupsButton, BrulionAuxiliaryView.BackupsView);
        ApplyAuxiliaryButtonLocalization(AuxLogsButton, BrulionAuxiliaryView.LogsView);

        foreach (object item in SettingsSectionList.Items)
        {
            if (item is ListBoxItem { Tag: string tag } listItem)
            {
                foreach (BrulionSettingsSectionDescriptor sec in BrulionRegistries.SettingsSections)
                {
                    if (string.Equals(sec.Id, tag, StringComparison.OrdinalIgnoreCase))
                    {
                        listItem.Content = ViewModel.GetSettingsSectionTitle(sec.Section);
                        AutomationProperties.SetName(listItem, ViewModel.GetSettingsSectionAutomationName(sec.Section));
                        break;
                    }
                }
            }
        }
    }

    private void ApplyDestinationItemLocalization(NavigationViewItem? navItem)
    {
        if (navItem?.Tag is not string tag
            || !BrulionRegistries.TryParseDestination(tag, out BrulionDestinationDescriptor desc))
        {
            return;
        }
        navItem.Content = ViewModel.GetDestinationLabel(desc.Kind);
        AutomationProperties.SetName(navItem, ViewModel.GetDestinationAutomationName(desc.Kind));
        AutomationProperties.SetHelpText(navItem, BrulionRegistries.GetLocalizedDestinationHelpText(desc.Kind, ViewModel.Locale));
    }

    private void ApplyAuxiliaryButtonLocalization(Button button, BrulionAuxiliaryView view)
    {
        button.Content = ViewModel.GetAuxiliaryTitle(view);
        AutomationProperties.SetName(button, ViewModel.GetAuxiliaryAutomationName(view));
        AutomationProperties.SetHelpText(button, BrulionRegistries.GetLocalizedAuxiliaryHelpText(view, ViewModel.Locale));
    }

    private void ApplyControlAccessibility(DependencyObject element, string automationId)
    {
        AutomationProperties.SetName(element, ViewModel.GetControlAutomationName(automationId));
        string help = ViewModel.GetControlHelpText(automationId);
        if (!string.IsNullOrEmpty(help))
        {
            AutomationProperties.SetHelpText(element, help);
        }
    }

    private void NavView_SelectionChanged(NavigationView sender, NavigationViewSelectionChangedEventArgs args)
    {
        if (!_initialized)
        {
            return;
        }
        if (ViewModel.IsAppLocked)
        {
            SyncAppLockOverlay();
            return;
        }
        if (args.IsSettingsSelected)
        {
            _ = ViewModel.NavigateTo(BrulionDestinationKind.Settings);
            SyncActiveDestinationView();
            SyncStatusBanners();
            return;
        }
        if (args.SelectedItemContainer?.Tag is string tag
            && BrulionRegistries.TryParseDestination(tag, out BrulionDestinationDescriptor desc))
        {
            _ = ViewModel.NavigateTo(desc.Kind);
            _ = ViewModel.PollEvents();
            SyncActiveDestinationView();
            SyncStatusBanners();
        }
    }

    private void PageTreeList_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (!_initialized || ViewModel.IsAppLocked)
        {
            return;
        }
        if (PageTreeList.SelectedItem is not BrulionTreeItemModel item)
        {
            return;
        }
        if (item.IsFolder)
        {
            ViewModel.ToggleFolderExpanded(item.Path);
            PageTreeList.SelectedItem = null;
            return;
        }
        try
        {
            _ = ViewModel.OpenNote(item.Path);
            _ = ViewModel.PollEvents();
            SyncActiveDestinationView();
        }
        catch (Exception)
        {
            // ViewModel already preserves unsaved changes and announces failure.
        }
        SyncStatusBanners();
    }

    private void AllPagesList_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (AllPagesList.SelectedItem is BrulionPageMetaModel page)
        {
            AllPagesList.SelectedItem = null;
            _ = ViewModel.OpenNote(page.Path);
            SyncActiveDestinationView();
            SyncStatusBanners();
        }
    }

    private void SearchRunButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked)
        {
            return;
        }
        _ = ViewModel.Search(ViewModel.SearchQuery);
        SyncStatusBanners();
    }

    private void SearchHitsList_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (SearchHitsList.SelectedItem is BrulionSearchHitModel hit)
        {
            SearchHitsList.SelectedItem = null;
            _ = ViewModel.OpenNote(hit.Path);
            SyncActiveDestinationView();
            SyncStatusBanners();
        }
    }

    private void TagsList_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (TagsList.SelectedItem is BrulionTagItemModel tag)
        {
            ViewModel.SelectTag(tag.Tag);
        }
    }

    private void TagPagesList_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (TagPagesList.SelectedItem is string pagePath && !string.IsNullOrWhiteSpace(pagePath))
        {
            TagPagesList.SelectedItem = null;
            _ = ViewModel.OpenNote(pagePath);
            SyncActiveDestinationView();
            SyncStatusBanners();
        }
    }

    private void CalendarItemsList_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (CalendarItemsList.SelectedItem is BrulionCalendarItemModel item && !string.IsNullOrWhiteSpace(item.Path))
        {
            CalendarItemsList.SelectedItem = null;
            _ = ViewModel.OpenNote(item.Path);
            SyncActiveDestinationView();
            SyncStatusBanners();
        }
    }

    private void AddTaskButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked)
        {
            return;
        }
        string text = NewTaskBox.Text.Trim();
        if (string.IsNullOrEmpty(text))
        {
            return;
        }
        BrulionRpcResponse resp = ViewModel.AddTask(text);
        if (resp.IsOk)
        {
            NewTaskBox.Text = string.Empty;
        }
        SyncStatusBanners();
    }

    private void TaskCheckBox_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked || sender is not CheckBox { Tag: BrulionTaskItemModel task })
        {
            return;
        }
        try
        {
            _ = ViewModel.ToggleTask(task.Path, task.LineIdx);
            _ = ViewModel.PollEvents();
        }
        catch (Exception)
        {
            // ViewModel keeps dirty state intact on failure.
        }
        SyncStatusBanners();
    }

    private void FlashcardRevealButton_Click(object sender, RoutedEventArgs e)
    {
        ViewModel.RevealFlashcardAnswer();
        SyncDomainPanelDetails();
    }

    private void FlashcardGradeButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked
            || ViewModel.CurrentFlashcard is not BrulionFlashcardModel card
            || sender is not Button { Tag: string grade })
        {
            return;
        }
        _ = ViewModel.ReviewFlashcard(card.Id, grade);
        SyncDomainPanelDetails();
        SyncStatusBanners();
    }

    private void AddHabitButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked)
        {
            return;
        }
        string name = NewHabitBox.Text.Trim();
        if (string.IsNullOrEmpty(name))
        {
            return;
        }
        BrulionRpcResponse resp = ViewModel.CreateHabit(name);
        if (resp.IsOk)
        {
            NewHabitBox.Text = string.Empty;
        }
        SyncStatusBanners();
    }

    private void HabitToggleButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked || sender is not Button { Tag: string name })
        {
            return;
        }
        _ = ViewModel.ToggleHabit(name);
        SyncStatusBanners();
    }

    private void GymLogSetButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked)
        {
            return;
        }
        string exercise = GymExerciseBox.Text.Trim();
        if (string.IsNullOrEmpty(exercise))
        {
            return;
        }
        double weight = double.TryParse(GymWeightBox.Text.Trim(), NumberStyles.Float, CultureInfo.InvariantCulture, out double w) ? w : 60.0;
        ulong reps = ulong.TryParse(GymRepsBox.Text.Trim(), NumberStyles.Integer, CultureInfo.InvariantCulture, out ulong r) ? r : 8;
        ulong sets = ulong.TryParse(GymSetsBox.Text.Trim(), NumberStyles.Integer, CultureInfo.InvariantCulture, out ulong s) ? s : 3;
        _ = ViewModel.LogGymSet(exercise, weight, reps, sets);
        SyncDomainPanelDetails();
        SyncStatusBanners();
    }

    private void EditorModeToggleButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked)
        {
            return;
        }
        ViewModel.ToggleOutlinerMode();
        SyncEditorModeView();
        RestoreFocusToTarget(ViewModel.FocusTargetAutomationId);
        SyncStatusBanners();
    }

    private void OutlinerBlocksList_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (ViewModel.IsAppLocked || OutlinerBlocksList.SelectedItem is not BrulionBlockNode node)
        {
            return;
        }
        ViewModel.SelectOutlineBlock(node.Index);
    }

    private void OutlinerTaskCheckBox_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked || sender is not CheckBox { Tag: int blockIndex })
        {
            return;
        }
        try
        {
            _ = ViewModel.ToggleOutlineTask(blockIndex, persistNow: !string.IsNullOrWhiteSpace(ViewModel.ActivePageId));
        }
        catch (Exception)
        {
            // ViewModel keeps dirty state intact on persistence failure.
        }
        SyncStatusBanners();
    }

    private void OutlinerIndentButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked) return;
        _ = ViewModel.IndentOutlineBlock(ViewModel.SelectedBlockIndex);
        SyncStatusBanners();
    }

    private void OutlinerOutdentButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked) return;
        _ = ViewModel.OutdentOutlineBlock(ViewModel.SelectedBlockIndex);
        SyncStatusBanners();
    }

    private void OutlinerMoveUpButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked) return;
        _ = ViewModel.MoveOutlineBlockUp(ViewModel.SelectedBlockIndex);
        SyncStatusBanners();
    }

    private void OutlinerMoveDownButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked) return;
        _ = ViewModel.MoveOutlineBlockDown(ViewModel.SelectedBlockIndex);
        SyncStatusBanners();
    }

    private void OutlinerFoldButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked) return;
        _ = ViewModel.ToggleBlockFold(ViewModel.SelectedBlockIndex);
        SyncStatusBanners();
    }

    private void OutlinerApplyEditButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked) return;
        _ = ViewModel.EditOutlineBlock(ViewModel.SelectedBlockIndex, ViewModel.SelectedBlockEditText);
        SyncStatusBanners();
    }

    private void OutlinerInsertButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked) return;
        _ = ViewModel.InsertOutlineBlockAfter(ViewModel.SelectedBlockIndex, string.Empty, BrulionBlockKind.Bullet);
        SyncStatusBanners();
    }

    private void OutlinerDeleteButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked) return;
        _ = ViewModel.DeleteOutlineBlock(ViewModel.SelectedBlockIndex);
        SyncStatusBanners();
    }

    private void OutlinerLinksList_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (ViewModel.IsAppLocked || OutlinerLinksList.SelectedItem is not BrulionInlineSpan span)
        {
            return;
        }
        OutlinerLinksList.SelectedItem = null;
        if (span.Kind == BrulionInlineSpanKind.Wikilink)
        {
            _ = ViewModel.ActivateWikilink(span.Target);
            SyncActiveDestinationView();
        }
        else if (span.Kind == BrulionInlineSpanKind.Tag)
        {
            _ = ViewModel.ActivateTag(span.Target);
            SyncActiveDestinationView();
        }
        SyncStatusBanners();
    }

    private void BasesList_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (BasesList.SelectedItem is BrulionBaseSummaryModel b)
        {
            _ = ViewModel.SelectBase(b.Path);
            SyncDomainPanelDetails();
            SyncStatusBanners();
        }
    }

    private void BaseRowsList_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (ViewModel.IsAppLocked)
        {
            return;
        }
        int idx = BaseRowsList.SelectedIndex;
        if (idx >= 0)
        {
            ViewModel.SelectBaseRow(idx);
            SyncDomainPanelDetails();
        }
    }

    private void BasesSortColumnCombo_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (!_initialized || ViewModel.IsAppLocked) return;
        if (BasesSortColumnCombo.SelectedItem is string colId && !string.IsNullOrWhiteSpace(colId))
        {
            ViewModel.SortBaseByColumn(colId, ViewModel.BaseSortDescending);
            SyncDomainPanelDetails();
        }
    }

    private void BasesSortDirButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked) return;
        string colId = string.IsNullOrWhiteSpace(ViewModel.BaseSortColumnId)
            ? ViewModel.BaseColumns.FirstOrDefault()?.Id ?? string.Empty
            : ViewModel.BaseSortColumnId;
        if (!string.IsNullOrWhiteSpace(colId))
        {
            ViewModel.SortBaseByColumn(colId, !ViewModel.BaseSortDescending);
            SyncDomainPanelDetails();
        }
    }

    private void BasesAddRowButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked) return;
        _ = ViewModel.AddBaseRow(ViewModel.BaseNewRowTitle);
        SyncDomainPanelDetails();
        SyncStatusBanners();
    }

    private void BasesDeleteRowButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked) return;
        _ = ViewModel.DeleteBaseRow(ViewModel.SelectedBaseRowIndex);
        SyncDomainPanelDetails();
        SyncStatusBanners();
    }

    private void BasesCellColumnCombo_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (!_initialized || ViewModel.IsAppLocked) return;
        if (BasesCellColumnCombo.SelectedItem is string colId && !string.IsNullOrWhiteSpace(colId))
        {
            ViewModel.SelectedBaseColumnId = colId;
            if (ViewModel.SelectedBaseRowIndex >= 0 && ViewModel.SelectedBaseRowIndex < ViewModel.BaseEditableRows.Count)
            {
                ViewModel.BaseCellEditValue = ViewModel.BaseEditableRows[ViewModel.SelectedBaseRowIndex].GetCellValue(colId);
            }
        }
    }

    private void BasesApplyCellButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked) return;
        _ = ViewModel.EditBaseCell(ViewModel.SelectedBaseRowIndex, ViewModel.SelectedBaseColumnId, ViewModel.BaseCellEditValue);
        SyncDomainPanelDetails();
        SyncStatusBanners();
    }

    private void BasesSaveButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked) return;
        _ = ViewModel.SaveActiveBase();
        SyncDomainPanelDetails();
        SyncStatusBanners();
    }

    private void CanvasList_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (CanvasList.SelectedItem is BrulionCanvasSummaryModel canvas)
        {
            _ = ViewModel.SelectCanvas(canvas.Path);
            SyncDomainPanelDetails();
            SyncStatusBanners();
        }
    }

    private void GraphNodesList_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (GraphNodesList.SelectedItem is BrulionGraphNodeModel node && !string.IsNullOrWhiteSpace(node.Id))
        {
            GraphNodesList.SelectedItem = null;
            _ = ViewModel.OpenNote(node.Id);
            SyncActiveDestinationView();
            SyncStatusBanners();
        }
    }

    private void AgentThreadsList_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (AgentThreadsList.SelectedItem is BrulionAgentThreadModel thread)
        {
            ViewModel.SelectAgentThread(thread.Id);
            SyncDomainPanelDetails();
        }
    }

    private void AgentSendButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked)
        {
            return;
        }
        string prompt = AgentPromptBox.Text.Trim();
        if (string.IsNullOrEmpty(prompt))
        {
            return;
        }
        string threadId = ViewModel.SelectedAgentThread?.Id ?? "default";
        BrulionRpcResponse resp = ViewModel.RecordAgentTurn(threadId, prompt);
        if (resp.IsOk)
        {
            AgentPromptBox.Text = string.Empty;
        }
        SyncDomainPanelDetails();
        SyncStatusBanners();
    }

    private void ExtensionToggle_Toggled(object sender, RoutedEventArgs e)
    {
        if (!_initialized || ViewModel.IsAppLocked || sender is not ToggleSwitch { Tag: string extId } toggle)
        {
            return;
        }
        BrulionExtensionModel? existing = ViewModel.Extensions.FirstOrDefault(x => string.Equals(x.Id, extId, StringComparison.Ordinal));
        if (existing is not null && existing.Enabled == toggle.IsOn)
        {
            return;
        }
        _ = ViewModel.ToggleExtension(extId, toggle.IsOn);
        SyncStatusBanners();
    }

    private void ExtensionContributionRunButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked || sender is not Button { Tag: BrulionExtensionContributionModel contrib })
        {
            return;
        }
        _ = ViewModel.ActivateContribution(contrib.ExtId, contrib.Kind, contrib.Id);
        SyncStatusBanners();
    }

    private void PdfInspectButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked)
        {
            return;
        }
        string path = string.IsNullOrWhiteSpace(PdfPathBox.Text) ? "document.pdf" : PdfPathBox.Text.Trim();
        _ = ViewModel.InspectPdfDocument(path);
        SyncDomainPanelDetails();
        SyncStatusBanners();
    }

    private void PdfRenderButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked) return;
        string path = string.IsNullOrWhiteSpace(PdfPathBox.Text) ? "document.pdf" : PdfPathBox.Text.Trim();
        _ = ViewModel.RenderPdfPage(path);
        SyncDomainPanelDetails();
        SyncStatusBanners();
    }

    private void PdfPrevPageButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked) return;
        string path = string.IsNullOrWhiteSpace(PdfPathBox.Text) ? "document.pdf" : PdfPathBox.Text.Trim();
        _ = ViewModel.PdfPrevPage(path);
        SyncDomainPanelDetails();
        SyncStatusBanners();
    }

    private void PdfNextPageButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked) return;
        string path = string.IsNullOrWhiteSpace(PdfPathBox.Text) ? "document.pdf" : PdfPathBox.Text.Trim();
        _ = ViewModel.PdfNextPage(path);
        SyncDomainPanelDetails();
        SyncStatusBanners();
    }

    private void PdfZoomOutButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked) return;
        string path = string.IsNullOrWhiteSpace(PdfPathBox.Text) ? "document.pdf" : PdfPathBox.Text.Trim();
        _ = ViewModel.PdfZoomOut(path);
        SyncDomainPanelDetails();
        SyncStatusBanners();
    }

    private void PdfZoomInButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked) return;
        string path = string.IsNullOrWhiteSpace(PdfPathBox.Text) ? "document.pdf" : PdfPathBox.Text.Trim();
        _ = ViewModel.PdfZoomIn(path);
        SyncDomainPanelDetails();
        SyncStatusBanners();
    }

    private void WebViewerCheckButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked)
        {
            return;
        }
        _ = ViewModel.CheckWebViewerUrl(WebViewerUrlBox.Text.Trim());
        SyncDomainPanelDetails();
        SyncStatusBanners();
    }

    private void SettingsSectionList_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (!_initialized)
        {
            return;
        }
        if (SettingsSectionList.SelectedItem is ListBoxItem { Tag: string tag })
        {
            foreach (BrulionSettingsSectionDescriptor desc in BrulionRegistries.SettingsSections)
            {
                if (string.Equals(desc.Id, tag, StringComparison.OrdinalIgnoreCase))
                {
                    _ = ViewModel.SelectSettingsSection(desc.Section);
                    SyncStatusBanners();
                    return;
                }
            }
        }
    }

    private async void AuxiliaryButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked || sender is not Button { Tag: string tag })
        {
            return;
        }
        if (!Enum.TryParse(tag, out BrulionAuxiliaryView view))
        {
            return;
        }

        _ = ViewModel.OpenAuxiliary(view);
        SyncStatusBanners();

        BrulionAuxiliaryDescriptor desc = BrulionRegistries.GetAuxiliary(view);
        if (view == BrulionAuxiliaryView.DrawingBoard)
        {
            await ShowDrawingBoardDialogAsync(desc);
            ViewModel.CloseAuxiliary();
            RestoreFocusToTarget(ViewModel.FocusTargetAutomationId);
            return;
        }

        UIElement body = view switch
        {
            BrulionAuxiliaryView.StartView => BuildStartDialogBody(desc),
            BrulionAuxiliaryView.IntroView => BuildIntroDialogBody(desc),
            BrulionAuxiliaryView.ScanView => BuildScanDialogBody(desc),
            BrulionAuxiliaryView.BackupsView => BuildBackupsDialogBody(desc),
            BrulionAuxiliaryView.LogsView => BuildLogsDialogBody(desc),
            _ => new TextBlock { Text = desc.Description, TextWrapping = TextWrapping.Wrap },
        };

        var dialog = new ContentDialog
        {
            Title = ViewModel.GetAuxiliaryTitle(view),
            Content = body,
            CloseButtonText = ViewModel.LocalizedString("common.close"),
            XamlRoot = RootGrid.XamlRoot,
        };
        AutomationProperties.SetAutomationId(dialog, $"{desc.AutomationId}.dialog");
        AutomationProperties.SetName(dialog, ViewModel.GetAuxiliaryAutomationName(view));
        _activeDialog = dialog;
        try
        {
            _ = await dialog.ShowAsync();
        }
        finally
        {
            _activeDialog = null;
            ViewModel.CloseAuxiliary();
            RestoreFocusToTarget(ViewModel.FocusTargetAutomationId);
        }
    }

    private string LocText(string en, string pl, string de) => ViewModel.Locale switch
    {
        "pl" => pl,
        "de" => de,
        _ => en,
    };

    private UIElement BuildStartDialogBody(BrulionAuxiliaryDescriptor desc)
    {
        BrulionEngineStatusModel? status = ViewModel.EngineStatus;
        var panel = new StackPanel { Spacing = 8, MinWidth = 360 };
        panel.Children.Add(new TextBlock
        {
            Text = BrulionRegistries.GetLocalizedAuxiliaryHelpText(desc.View, ViewModel.Locale),
            TextWrapping = TextWrapping.Wrap,
        });
        if (status is not null)
        {
            string readyLabel = status.Available
                ? LocText("ready", "gotowy", "bereit")
                : LocText("initializing", "uruchamianie", "wird gestartet");
            panel.Children.Add(new TextBlock
            {
                Text = $"{LocText("Engine", "Silnik", "Engine")}: {status.Engine} ({readyLabel})",
                FontWeight = Microsoft.UI.Text.FontWeights.SemiBold,
            });
            panel.Children.Add(new TextBlock
            {
                Text = LocText(
                    $"Contracts: {status.RpcCount} RPCs · {status.HostCommandCount} host commands",
                    $"Kontrakty: {status.RpcCount} RPC · {status.HostCommandCount} poleceń hosta",
                    $"Verträge: {status.RpcCount} RPCs · {status.HostCommandCount} Host-Befehle"),
            });
            panel.Children.Add(new TextBlock
            {
                Text = $"{LocText("Crypto TCB", "Kryptografia TCB", "Krypto-TCB")}: {status.CryptoTcb}",
            });
            panel.Children.Add(new TextBlock
            {
                Text = status.VaultOpen
                    ? LocText(
                        $"Notebook: {status.VaultRoot} ({status.PageCount} pages)",
                        $"Notatnik: {status.VaultRoot} ({status.PageCount} stron)",
                        $"Notizbuch: {status.VaultRoot} ({status.PageCount} Seiten)")
                    : LocText("Notebook: none open", "Notatnik: brak otwartego", "Notizbuch: keines geöffnet"),
            });
            if (status.RecentVaults.Count > 0)
            {
                panel.Children.Add(new TextBlock
                {
                    Text = LocText("Recent notebooks", "Ostatnie notatniki", "Zuletzt verwendete Notizbücher"),
                    FontWeight = Microsoft.UI.Text.FontWeights.SemiBold,
                    Margin = new Thickness(0, 6, 0, 0),
                });
                foreach (string recent in status.RecentVaults)
                {
                    var btn = new Button { Content = recent, HorizontalAlignment = HorizontalAlignment.Stretch };
                    AutomationProperties.SetAutomationId(btn, $"aux.start.recent.{BrulionJsonDecoders.SanitizeId(recent)}");
                    AutomationProperties.SetName(btn, LocText(
                        $"Open recent notebook {recent}",
                        $"Otwórz ostatni notatnik {recent}",
                        $"Zuletzt verwendetes Notizbuch öffnen {recent}"));
                    btn.Click += (_, _) =>
                    {
                        _ = ViewModel.OpenVault(recent);
                        _activeDialog?.Hide();
                    };
                    panel.Children.Add(btn);
                }
            }
        }
        return panel;
    }

    private UIElement BuildIntroDialogBody(BrulionAuxiliaryDescriptor desc)
    {
        var panel = new StackPanel { Spacing = 8, MinWidth = 360 };
        panel.Children.Add(new TextBlock
        {
            Text = ViewModel.LocalizedString("app.name"),
            FontSize = 18,
            FontWeight = Microsoft.UI.Text.FontWeights.SemiBold,
        });
        panel.Children.Add(new TextBlock
        {
            Text = BrulionRegistries.GetLocalizedAuxiliaryHelpText(desc.View, ViewModel.Locale),
            TextWrapping = TextWrapping.Wrap,
        });
        panel.Children.Add(new TextBlock { Text = $"• {LocText("Language", "Język", "Sprache")}: {ViewModel.Locale.ToUpperInvariant()}" });
        panel.Children.Add(new TextBlock { Text = $"• {LocText("Theme", "Motyw", "Design")}: {ViewModel.ThemeName}" });
        panel.Children.Add(new TextBlock
        {
            Text = LocText(
                "• Shortcuts: Ctrl+K switcher, Ctrl+N new note, Ctrl+S save, Ctrl+Shift+F search, F11 focus",
                "• Skróty: Ctrl+K paleta, Ctrl+N nowa notatka, Ctrl+S zapisz, Ctrl+Shift+F szukaj, F11 skupienie",
                "• Kürzel: Ctrl+K Palette, Ctrl+N neue Notiz, Ctrl+S speichern, Ctrl+Shift+F Suche, F11 Fokus"),
            TextWrapping = TextWrapping.Wrap,
        });
        return panel;
    }

    private UIElement BuildScanDialogBody(BrulionAuxiliaryDescriptor desc)
    {
        var panel = new StackPanel { Spacing = 8, MinWidth = 360 };
        panel.Children.Add(new TextBlock
        {
            Text = BrulionRegistries.GetLocalizedAuxiliaryHelpText(desc.View, ViewModel.Locale),
            TextWrapping = TextWrapping.Wrap,
        });
        var statusText = new TextBlock
        {
            Text = string.IsNullOrWhiteSpace(ViewModel.ScanStatusMessage)
                ? LocText(
                    "Document corner detection requires an attached host image codec runtime.",
                    "Wykrywanie narożników dokumentu wymaga podłączonego kodeka obrazów hosta.",
                    "Die Dokumentecken-Erkennung erfordert eine verbundene Bildcodec-Laufzeit.")
                : ViewModel.ScanStatusMessage,
            TextWrapping = TextWrapping.Wrap,
        };
        var detectBtn = new Button
        {
            Content = LocText("Detect corners", "Wykryj narożniki", "Ecken erkennen"),
            HorizontalAlignment = HorizontalAlignment.Stretch,
        };
        AutomationProperties.SetAutomationId(detectBtn, "aux.scan.detect");
        AutomationProperties.SetName(detectBtn, LocText("Detect document corners", "Wykryj narożniki dokumentu", "Dokumentecken erkennen"));
        detectBtn.Click += (_, _) =>
        {
            _ = ViewModel.RunScanCornerDetection("scan-input.png");
            statusText.Text = ViewModel.ScanStatusMessage;
            SyncStatusBanners();
        };
        var exportBtn = new Button
        {
            Content = LocText("Export scan to PDF", "Eksportuj skan do PDF", "Scan als PDF exportieren"),
            HorizontalAlignment = HorizontalAlignment.Stretch,
        };
        AutomationProperties.SetAutomationId(exportBtn, "aux.scan.exportPdf");
        AutomationProperties.SetName(exportBtn, LocText("Export scanned pages to PDF", "Eksportuj zeskanowane strony do PDF", "Gescannte Seiten als PDF exportieren"));
        exportBtn.Click += (_, _) =>
        {
            _ = ViewModel.ExportScanPdf("scan-output.pdf");
            statusText.Text = ViewModel.ScanStatusMessage;
            SyncStatusBanners();
        };
        panel.Children.Add(statusText);
        panel.Children.Add(detectBtn);
        panel.Children.Add(exportBtn);
        return panel;
    }

    private UIElement BuildBackupsDialogBody(BrulionAuxiliaryDescriptor desc)
    {
        var panel = new StackPanel { Spacing = 8, MinWidth = 400 };
        panel.Children.Add(new TextBlock
        {
            Text = BrulionRegistries.GetLocalizedAuxiliaryHelpText(desc.View, ViewModel.Locale),
            TextWrapping = TextWrapping.Wrap,
        });
        var listPanel = new StackPanel { Spacing = 6 };

        void RebuildBackupRows()
        {
            listPanel.Children.Clear();
            if (ViewModel.Backups.Count == 0)
            {
                listPanel.Children.Add(new TextBlock
                {
                    Text = LocText("No backups yet.", "Brak kopii zapasowych.", "Noch keine Sicherungen."),
                });
                return;
            }
            foreach (BrulionBackupItemModel bk in ViewModel.Backups)
            {
                var row = new Grid { ColumnSpacing = 8 };
                row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
                row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
                var info = new StackPanel { Spacing = 2 };
                info.Children.Add(new TextBlock { Text = bk.Id, FontWeight = Microsoft.UI.Text.FontWeights.SemiBold });
                info.Children.Add(new TextBlock { Text = bk.Summary, FontSize = 12 });
                Grid.SetColumn(info, 0);
                var restoreBtn = new Button
                {
                    Content = LocText("Restore", "Przywróć", "Wiederherstellen"),
                    Tag = bk.Id,
                };
                AutomationProperties.SetAutomationId(restoreBtn, $"aux.backups.restore.{BrulionJsonDecoders.SanitizeId(bk.Id)}");
                AutomationProperties.SetName(restoreBtn, LocText(
                    $"Restore backup {bk.Id}",
                    $"Przywróć kopię zapasową {bk.Id}",
                    $"Sicherung wiederherstellen {bk.Id}"));
                restoreBtn.Click += (_, _) =>
                {
                    _ = ViewModel.RestoreBackup(bk.Id);
                    RebuildBackupRows();
                    SyncStatusBanners();
                };
                Grid.SetColumn(restoreBtn, 1);
                row.Children.Add(info);
                row.Children.Add(restoreBtn);
                listPanel.Children.Add(row);
            }
        }

        var createBtn = new Button
        {
            Content = LocText("Create backup", "Utwórz kopię zapasową", "Sicherung erstellen"),
            HorizontalAlignment = HorizontalAlignment.Stretch,
        };
        AutomationProperties.SetAutomationId(createBtn, "aux.backups.create");
        AutomationProperties.SetName(createBtn, LocText("Create notebook backup", "Utwórz kopię zapasową notatnika", "Notizbuchsicherung erstellen"));
        createBtn.Click += (_, _) =>
        {
            _ = ViewModel.CreateBackup();
            RebuildBackupRows();
            SyncStatusBanners();
        };
        panel.Children.Add(createBtn);
        panel.Children.Add(new ScrollViewer { MaxHeight = 240, Content = listPanel });
        RebuildBackupRows();
        return panel;
    }

    private UIElement BuildLogsDialogBody(BrulionAuxiliaryDescriptor desc)
    {
        var panel = new StackPanel { Spacing = 8, MinWidth = 420 };
        panel.Children.Add(new TextBlock
        {
            Text = BrulionRegistries.GetLocalizedAuxiliaryHelpText(desc.View, ViewModel.Locale),
            TextWrapping = TextWrapping.Wrap,
        });
        var listPanel = new StackPanel { Spacing = 4 };

        void RebuildLogRows()
        {
            listPanel.Children.Clear();
            if (ViewModel.DiagLogs.Count == 0)
            {
                listPanel.Children.Add(new TextBlock
                {
                    Text = LocText("No diagnostic log entries.", "Brak wpisów w dzienniku diagnostycznym.", "Keine Diagnoseprotokolleinträge."),
                });
                return;
            }
            foreach (BrulionDiagLogModel entry in ViewModel.DiagLogs)
            {
                listPanel.Children.Add(new TextBlock
                {
                    Text = entry.FormattedLine,
                    TextWrapping = TextWrapping.Wrap,
                    FontSize = 12,
                });
            }
        }

        var actions = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        var refreshBtn = new Button { Content = LocText("Refresh", "Odśwież", "Aktualisieren") };
        AutomationProperties.SetAutomationId(refreshBtn, "aux.logs.refresh");
        AutomationProperties.SetName(refreshBtn, LocText("Refresh diagnostic logs", "Odśwież dziennik diagnostyczny", "Diagnoseprotokolle aktualisieren"));
        refreshBtn.Click += (_, _) =>
        {
            _ = ViewModel.RefreshDiagLogs();
            RebuildLogRows();
        };
        var clearBtn = new Button { Content = LocText("Clear logs", "Wyczyść dziennik", "Protokolle leeren") };
        AutomationProperties.SetAutomationId(clearBtn, "aux.logs.clear");
        AutomationProperties.SetName(clearBtn, LocText("Clear diagnostic logs", "Wyczyść dziennik diagnostyczny", "Diagnoseprotokolle leeren"));
        clearBtn.Click += (_, _) =>
        {
            _ = ViewModel.ClearDiagLogs();
            RebuildLogRows();
            SyncStatusBanners();
        };
        actions.Children.Add(refreshBtn);
        actions.Children.Add(clearBtn);
        panel.Children.Add(actions);
        panel.Children.Add(new ScrollViewer { MaxHeight = 260, Content = listPanel });
        RebuildLogRows();
        return panel;
    }

    private async System.Threading.Tasks.Task ShowDrawingBoardDialogAsync(BrulionAuxiliaryDescriptor desc)
    {
        var strokes = new List<BrulionDrawingStroke>();
        List<BrulionStrokePoint>? activePoints = null;
        Polyline? activeLine = null;
        var accentBrush = BrushFromHex(ViewModel.AccentHex);
        var surfaceBrush = BrushFromHex(ViewModel.PaneBackgroundHex);

        var canvas = new Canvas
        {
            Width = 420,
            Height = 240,
            Background = surfaceBrush,
        };
        AutomationProperties.SetAutomationId(canvas, "aux.drawing.canvas");
        AutomationProperties.SetName(canvas, ViewModel.GetAuxiliaryAutomationName(BrulionAuxiliaryView.DrawingBoard));

        canvas.PointerPressed += (_, args) =>
        {
            Point pt = args.GetCurrentPoint(canvas).Position;
            activePoints = [new BrulionStrokePoint(pt.X, pt.Y)];
            activeLine = new Polyline { Stroke = accentBrush, StrokeThickness = 2.0 };
            activeLine.Points.Add(pt);
            canvas.Children.Add(activeLine);
        };
        canvas.PointerMoved += (_, args) =>
        {
            if (activePoints is null || activeLine is null)
            {
                return;
            }
            Point pt = args.GetCurrentPoint(canvas).Position;
            activePoints.Add(new BrulionStrokePoint(pt.X, pt.Y));
            activeLine.Points.Add(pt);
        };
        canvas.PointerReleased += (_, _) =>
        {
            if (activePoints is not null && activePoints.Count > 0)
            {
                strokes.Add(new BrulionDrawingStroke(
                    $"stroke-{strokes.Count + 1}",
                    ViewModel.AccentHex,
                    2.0,
                    activePoints));
            }
            activePoints = null;
            activeLine = null;
        };

        var dialog = new ContentDialog
        {
            Title = ViewModel.GetAuxiliaryTitle(BrulionAuxiliaryView.DrawingBoard),
            Content = canvas,
            PrimaryButtonText = ViewModel.LocalizedString("common.save"),
            CloseButtonText = ViewModel.LocalizedString("common.close"),
            XamlRoot = RootGrid.XamlRoot,
        };
        AutomationProperties.SetAutomationId(dialog, $"{desc.AutomationId}.dialog");
        AutomationProperties.SetName(dialog, ViewModel.GetAuxiliaryAutomationName(BrulionAuxiliaryView.DrawingBoard));
        _activeDialog = dialog;
        try
        {
            ContentDialogResult result = await dialog.ShowAsync();
            if (result == ContentDialogResult.Primary && strokes.Count > 0)
            {
                _ = ViewModel.Auxiliary.SaveStrokes("WinUISketch.drawing.json", ViewModel.SurfaceBackgroundHex, strokes);
            }
        }
        finally
        {
            _activeDialog = null;
        }
    }

    private void SaveButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked)
        {
            return;
        }
        try
        {
            _ = ViewModel.SaveActivePage();
            _ = ViewModel.PollEvents();
        }
        catch (Exception)
        {
            // ViewModel already preserved dirty state and populated honest announcement.
        }
        SyncStatusBanners();
    }

    private void NewNoteButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked)
        {
            return;
        }
        try
        {
            string path = $"Note-{DateTime.UtcNow:yyyyMMdd-HHmmss}.md";
            _ = ViewModel.CreatePage(path, "# New Note\n\n");
            _ = ViewModel.NavigateTo(BrulionDestinationKind.Page, path);
            _ = ViewModel.PollEvents();
            SyncActiveDestinationView();
        }
        catch (Exception)
        {
            // Dirty flush failed; unsaved edits remain protected in the active buffer.
        }
        SyncStatusBanners();
    }

    private void JournalButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked)
        {
            return;
        }
        try
        {
            _ = ViewModel.OpenJournal(DateTime.UtcNow.ToString("yyyy-MM-dd"));
            _ = ViewModel.PollEvents();
            SyncActiveDestinationView();
        }
        catch (Exception)
        {
            // Dirty flush failed; unsaved edits remain protected.
        }
        SyncStatusBanners();
    }

    private void FocusModeButton_Click(object sender, RoutedEventArgs e)
    {
        _ = ViewModel.ToggleFocusMode();
        SyncStatusBanners();
    }

    private void ThemeButton_Click(object sender, RoutedEventArgs e)
    {
        ViewModel.IsDarkTheme = !ViewModel.IsDarkTheme;
        ApplyThemeBrushes();
        SyncStatusBanners();
    }

    private void LockNowButton_Click(object sender, RoutedEventArgs e)
    {
        _ = ViewModel.LockApp();
        SyncStatusBanners();
        SyncAppLockOverlay();
    }

    private void AppLockUnlockButton_Click(object sender, RoutedEventArgs e)
    {
        SubmitAppLockUnlock();
    }

    private void AppLockPinBox_KeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (e.Key == VirtualKey.Enter)
        {
            SubmitAppLockUnlock();
            e.Handled = true;
        }
    }

    private void SubmitAppLockUnlock()
    {
        string entered = AppLockPinBox.Password;
        AppLockPinBox.Password = string.Empty;
        _ = ViewModel.UnlockApp(entered);
        SyncStatusBanners();
        SyncAppLockOverlay();
    }

    private void CloseToTrayToggle_Toggled(object sender, RoutedEventArgs e)
    {
        if (!_initialized)
        {
            return;
        }
        _ = ViewModel.SetCloseToTray(CloseToTrayToggle.IsOn);
        SyncStatusBanners();
    }

    private void LocaleCombo_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (!_initialized)
        {
            return;
        }
        if (LocaleCombo.SelectedItem is ComboBoxItem { Tag: string locale })
        {
            _ = ViewModel.SetLocale(locale);
            ApplyLocalizedUiAndAccessibility();
            SyncDomainPanelDetails();
            SyncStatusBanners();
        }
    }

    private void SearchBox_KeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked)
        {
            return;
        }
        if (e.Key == VirtualKey.Enter)
        {
            _ = ViewModel.Search(ViewModel.SearchQuery);
            _ = ViewModel.NavigateTo(BrulionDestinationKind.Search);
            SyncActiveDestinationView();
            SyncStatusBanners();
        }
        else if (e.Key == VirtualKey.Escape)
        {
            if (ViewModel.DismissActiveOverlay())
            {
                SyncStatusBanners();
                RestoreFocusToTarget(ViewModel.FocusTargetAutomationId);
                e.Handled = true;
            }
        }
    }

    private void QuickSwitcherAccelerator_Invoked(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        if (ViewModel.OpenCommandPalette())
        {
            RestoreFocusToTarget(ViewModel.FocusTargetAutomationId);
        }
        args.Handled = true;
    }

    private void NewNoteAccelerator_Invoked(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        NewNoteButton_Click(sender, new RoutedEventArgs());
        args.Handled = true;
    }

    private void SaveNoteAccelerator_Invoked(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        SaveButton_Click(sender, new RoutedEventArgs());
        args.Handled = true;
    }

    private void SearchAccelerator_Invoked(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        if (!ViewModel.IsAppLocked)
        {
            _ = ViewModel.NavigateTo(BrulionDestinationKind.Search);
            SyncActiveDestinationView();
            RestoreFocusToTarget("pane.searchBox");
            SyncStatusBanners();
        }
        args.Handled = true;
    }

    private void FocusModeAccelerator_Invoked(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        _ = ViewModel.ToggleFocusMode();
        SyncStatusBanners();
        args.Handled = true;
    }

    private void DismissOverlayAccelerator_Invoked(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        if (ViewModel.IsAppLocked)
        {
            RestoreFocusToTarget("lock.pinInput");
            args.Handled = true;
            return;
        }
        if (_activeDialog is not null)
        {
            _activeDialog.Hide();
            args.Handled = true;
            return;
        }
        if (ViewModel.DismissActiveOverlay())
        {
            SyncStatusBanners();
            RestoreFocusToTarget(ViewModel.FocusTargetAutomationId);
            args.Handled = true;
        }
    }
}
