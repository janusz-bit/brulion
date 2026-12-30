using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Runtime.InteropServices.WindowsRuntime;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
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
            string dirtyMarker = ViewModel.IsCanvasDirty ? " *" : string.Empty;
            CanvasSummaryText.Text = $"{canvasDoc.Path} · {canvasDoc.Summary}{dirtyMarker}";
        }
        else
        {
            CanvasSummaryText.Text = ViewModel.Canvases.Count == 0
                ? LocText("No canvas boards found.", "Nie znaleziono tablic Canvas.", "Keine Canvas-Boards gefunden.")
                : LocText("Select a canvas board.", "Wybierz tablicę Canvas.", "Canvas-Board auswählen.");
        }
        CanvasErrorInfoBar.IsOpen = !string.IsNullOrEmpty(ViewModel.CanvasErrorMessage);
        RenderCanvasInteractiveSurface();

        // Graph
        GraphSummaryText.Text = ViewModel.GraphData.Summary;
        GraphNodesList.ItemsSource = ViewModel.GraphData.Nodes;
        GraphEdgesList.ItemsSource = ViewModel.GraphData.Edges;
        RenderGraphInteractiveSurface();

        // Extension ViewTree
        ExtensionViewErrorInfoBar.IsOpen = !string.IsNullOrEmpty(ViewModel.ExtensionViewErrorMessage);
        RenderExtensionViewTreeHost();

        // Code Mode Git Diff & PTY
        CodeDiffStatusInfoBar.IsOpen = !string.IsNullOrEmpty(ViewModel.CodeDiffStatusMessage)
            || !string.IsNullOrEmpty(ViewModel.CodeDiffErrorMessage);
        PtyStatusInfoBar.IsOpen = !string.IsNullOrEmpty(ViewModel.PtyBannerMessage);
        PtyStatusInfoBar.Severity = ViewModel.PtyHasError ? InfoBarSeverity.Warning : InfoBarSeverity.Success;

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
            CanvasAddNodeBox.Text = string.Empty;
            CanvasErrorInfoBar.IsOpen = false;
            CanvasInteractiveSurface.Children.Clear();
            GraphInteractiveSurface.Children.Clear();
            ExtensionViewActionBox.Text = string.Empty;
            ExtensionViewErrorInfoBar.IsOpen = false;
            ExtensionViewTreeHost.Children.Clear();
            CodeDiffStatusInfoBar.IsOpen = false;
            PtyInputBox.Text = string.Empty;
            PtyStatusInfoBar.IsOpen = false;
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

        // Wave 2: Interactive Canvas & Graph controls
        CanvasZoomOutButton.Content = ViewModel.GetControlLabel("canvas.zoomOutButton");
        ApplyControlAccessibility(CanvasZoomOutButton, "canvas.zoomOutButton");
        CanvasZoomInButton.Content = ViewModel.GetControlLabel("canvas.zoomInButton");
        ApplyControlAccessibility(CanvasZoomInButton, "canvas.zoomInButton");
        CanvasResetViewportButton.Content = ViewModel.GetControlLabel("canvas.resetViewportButton");
        ApplyControlAccessibility(CanvasResetViewportButton, "canvas.resetViewportButton");
        ApplyControlAccessibility(CanvasPanLeftButton, "canvas.panLeftButton");
        ApplyControlAccessibility(CanvasPanRightButton, "canvas.panRightButton");
        ApplyControlAccessibility(CanvasPanUpButton, "canvas.panUpButton");
        ApplyControlAccessibility(CanvasPanDownButton, "canvas.panDownButton");
        CanvasAddNodeBox.PlaceholderText = ViewModel.GetControlLabel("canvas.addNodeInput");
        ApplyControlAccessibility(CanvasAddNodeBox, "canvas.addNodeInput");
        CanvasAddNodeButton.Content = ViewModel.GetControlLabel("canvas.addNodeButton");
        ApplyControlAccessibility(CanvasAddNodeButton, "canvas.addNodeButton");
        CanvasMoveSelectedButton.Content = ViewModel.GetControlLabel("canvas.moveSelectedButton");
        ApplyControlAccessibility(CanvasMoveSelectedButton, "canvas.moveSelectedButton");
        CanvasDeleteSelectedButton.Content = ViewModel.GetControlLabel("canvas.deleteSelectedButton");
        ApplyControlAccessibility(CanvasDeleteSelectedButton, "canvas.deleteSelectedButton");
        CanvasActivateSelectedButton.Content = ViewModel.GetControlLabel("canvas.activateSelectedButton");
        ApplyControlAccessibility(CanvasActivateSelectedButton, "canvas.activateSelectedButton");
        CanvasSaveButton.Content = ViewModel.GetControlLabel("canvas.saveButton");
        ApplyControlAccessibility(CanvasSaveButton, "canvas.saveButton");
        CanvasErrorInfoBar.Title = ViewModel.GetControlLabel("canvas.errorBanner");
        ApplyControlAccessibility(CanvasErrorInfoBar, "canvas.errorBanner");
        ApplyControlAccessibility(CanvasInteractiveSurface, "canvas.surface");
        ApplyControlAccessibility(CanvasZoomLabelText, "canvas.zoomLabel");

        GraphZoomOutButton.Content = ViewModel.GetControlLabel("graph.zoomOutButton");
        ApplyControlAccessibility(GraphZoomOutButton, "graph.zoomOutButton");
        GraphZoomInButton.Content = ViewModel.GetControlLabel("graph.zoomInButton");
        ApplyControlAccessibility(GraphZoomInButton, "graph.zoomInButton");
        GraphResetViewportButton.Content = ViewModel.GetControlLabel("graph.resetViewportButton");
        ApplyControlAccessibility(GraphResetViewportButton, "graph.resetViewportButton");
        GraphActivateNodeButton.Content = ViewModel.GetControlLabel("graph.activateNodeButton");
        ApplyControlAccessibility(GraphActivateNodeButton, "graph.activateNodeButton");
        ApplyControlAccessibility(GraphInteractiveSurface, "graph.surface");
        ApplyControlAccessibility(GraphZoomLabelText, "graph.zoomLabel");

        // Wave 2: Extension ViewTree controls
        ExtensionRenderViewButton.Content = ViewModel.GetControlLabel("extension.renderViewButton");
        ApplyControlAccessibility(ExtensionRenderViewButton, "extension.renderViewButton");
        ExtensionViewActionBox.PlaceholderText = ViewModel.GetControlLabel("extension.viewActionInput");
        ApplyControlAccessibility(ExtensionViewActionBox, "extension.viewActionInput");
        ExtensionViewActionButton.Content = ViewModel.GetControlLabel("extension.viewActionButton");
        ApplyControlAccessibility(ExtensionViewActionButton, "extension.viewActionButton");
        ExtensionViewErrorInfoBar.Title = ViewModel.GetControlLabel("extension.viewErrorBanner");
        ApplyControlAccessibility(ExtensionViewErrorInfoBar, "extension.viewErrorBanner");
        ApplyControlAccessibility(ExtensionViewTreeHost, "extension.viewSurface");

        // Wave 2: Code mode Git-Diff & PTY controls
        CodeDiffHeaderText.Text = LocText("Git diff", "Diff Git", "Git-Diff");
        PtyHeaderText.Text = LocText("Terminal (PTY)", "Terminal (PTY)", "Terminal (PTY)");
        ApplyControlAccessibility(CodeDiffFilePicker, "projects.diffFilePicker");
        ApplyControlAccessibility(CodeDiffLinesList, "projects.diffList");
        CodeDiffStatusInfoBar.Title = ViewModel.GetControlLabel("projects.diffErrorBanner");
        ApplyControlAccessibility(CodeDiffStatusInfoBar, "projects.diffErrorBanner");
        PtyOpenButton.Content = ViewModel.GetControlLabel("projects.ptyOpenButton");
        ApplyControlAccessibility(PtyOpenButton, "projects.ptyOpenButton");
        PtyReadButton.Content = ViewModel.GetControlLabel("projects.ptyReadButton");
        ApplyControlAccessibility(PtyReadButton, "projects.ptyReadButton");
        PtyResizeButton.Content = ViewModel.GetControlLabel("projects.ptyResizeButton");
        ApplyControlAccessibility(PtyResizeButton, "projects.ptyResizeButton");
        PtyCloseButton.Content = ViewModel.GetControlLabel("projects.ptyCloseButton");
        ApplyControlAccessibility(PtyCloseButton, "projects.ptyCloseButton");
        PtyInputBox.PlaceholderText = ViewModel.GetControlLabel("projects.ptyInput");
        ApplyControlAccessibility(PtyInputBox, "projects.ptyInput");
        PtySendButton.Content = ViewModel.GetControlLabel("projects.ptySendButton");
        ApplyControlAccessibility(PtySendButton, "projects.ptySendButton");
        ApplyControlAccessibility(PtyOutputList, "projects.ptyOutputList");
        PtyStatusInfoBar.Title = ViewModel.GetControlLabel("projects.ptyStatusBanner");
        ApplyControlAccessibility(PtyStatusInfoBar, "projects.ptyStatusBanner");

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

    private void RenderCanvasInteractiveSurface()
    {
        CanvasInteractiveSurface.Children.Clear();
        BrulionCanvasDocModel? doc = ViewModel.SelectedCanvas;
        if (doc is null || ViewModel.IsAppLocked)
        {
            return;
        }
        var nodeMap = doc.Nodes.ToDictionary(n => n.Id, StringComparer.Ordinal);
        var edgeBrush = BrushFromHex("#52525c");
        var nodeBg = BrushFromHex(ViewModel.PaneBackgroundHex);
        var fgBrush = BrushFromHex(ViewModel.ForegroundHex);
        var accentBrush = BrushFromHex(ViewModel.AccentHex);
        var borderBrush = BrushFromHex("#2f2f37");

        foreach (BrulionCanvasEdgeModel edge in doc.Edges)
        {
            if (!nodeMap.TryGetValue(edge.FromNode, out BrulionCanvasNodeModel? from)
                || !nodeMap.TryGetValue(edge.ToNode, out BrulionCanvasNodeModel? to))
            {
                continue;
            }
            (double x1, double y1) = ViewModel.CanvasViewport.WorldToScreen(from.X + (from.Width > 0 ? from.Width : 200) * 0.5, from.Y + (from.Height > 0 ? from.Height : 96) * 0.5);
            (double x2, double y2) = ViewModel.CanvasViewport.WorldToScreen(to.X + (to.Width > 0 ? to.Width : 200) * 0.5, to.Y + (to.Height > 0 ? to.Height : 96) * 0.5);
            CanvasInteractiveSurface.Children.Add(new Line
            {
                X1 = x1,
                Y1 = y1,
                X2 = x2,
                Y2 = y2,
                Stroke = edgeBrush,
                StrokeThickness = 1.5,
            });
        }

        foreach (BrulionCanvasNodeModel node in doc.Nodes)
        {
            bool selected = string.Equals(node.Id, ViewModel.SelectedCanvasNodeId, StringComparison.Ordinal);
            double w = Math.Max(60.0, (node.Width > 0 ? node.Width : 200.0) * ViewModel.CanvasViewport.Zoom);
            double h = Math.Max(36.0, (node.Height > 0 ? node.Height : 96.0) * ViewModel.CanvasViewport.Zoom);
            (double sx, double sy) = ViewModel.CanvasViewport.WorldToScreen(node.X, node.Y);

            var card = new Border
            {
                Width = w,
                Height = h,
                Background = nodeBg,
                BorderBrush = selected ? accentBrush : borderBrush,
                BorderThickness = new Thickness(selected ? 2.0 : 1.0),
                CornerRadius = new CornerRadius(6),
                Padding = new Thickness(8),
                Child = new TextBlock
                {
                    Text = node.DisplayLabel,
                    Foreground = fgBrush,
                    FontSize = 12,
                    TextWrapping = TextWrapping.Wrap,
                },
            };
            Canvas.SetLeft(card, sx);
            Canvas.SetTop(card, sy);
            CanvasInteractiveSurface.Children.Add(card);
        }
    }

    private void RenderGraphInteractiveSurface()
    {
        GraphInteractiveSurface.Children.Clear();
        if (ViewModel.IsAppLocked || ViewModel.GraphLayoutNodes.Count == 0)
        {
            return;
        }
        var nodeMap = ViewModel.GraphLayoutNodes.ToDictionary(n => n.Id, StringComparer.Ordinal);
        var edgeBrush = BrushFromHex("#3d3d46");
        var nodeBg = BrushFromHex(ViewModel.PaneBackgroundHex);
        var fgBrush = BrushFromHex(ViewModel.ForegroundHex);
        var accentBrush = BrushFromHex(ViewModel.AccentHex);

        foreach (BrulionGraphEdgeModel edge in ViewModel.GraphData.Edges)
        {
            if (!nodeMap.TryGetValue(edge.Source, out BrulionGraphLayoutNode? src)
                || !nodeMap.TryGetValue(edge.Target, out BrulionGraphLayoutNode? dst))
            {
                continue;
            }
            (double x1, double y1) = ViewModel.GraphViewport.WorldToScreen(src.X, src.Y);
            (double x2, double y2) = ViewModel.GraphViewport.WorldToScreen(dst.X, dst.Y);
            GraphInteractiveSurface.Children.Add(new Line
            {
                X1 = x1,
                Y1 = y1,
                X2 = x2,
                Y2 = y2,
                Stroke = edgeBrush,
                StrokeThickness = 1.25,
            });
        }

        foreach (BrulionGraphLayoutNode node in ViewModel.GraphLayoutNodes)
        {
            bool selected = string.Equals(node.Id, ViewModel.SelectedGraphNodeId, StringComparison.Ordinal);
            (double sx, double sy) = ViewModel.GraphViewport.WorldToScreen(node.X, node.Y);
            double r = 14.0 + Math.Min(10.0, node.Degree * 1.5);
            var dot = new Ellipse
            {
                Width = r * 2.0,
                Height = r * 2.0,
                Fill = selected ? accentBrush : nodeBg,
                Stroke = accentBrush,
                StrokeThickness = selected ? 2.5 : 1.5,
            };
            Canvas.SetLeft(dot, sx - r);
            Canvas.SetTop(dot, sy - r);
            GraphInteractiveSurface.Children.Add(dot);

            var label = new TextBlock
            {
                Text = node.DisplayTitle,
                Foreground = fgBrush,
                FontSize = 11,
            };
            Canvas.SetLeft(label, sx + r + 4.0);
            Canvas.SetTop(label, sy - 8.0);
            GraphInteractiveSurface.Children.Add(label);
        }
    }

    private void RenderExtensionViewTreeHost()
    {
        ExtensionViewTreeHost.Children.Clear();
        if (ViewModel.IsAppLocked)
        {
            return;
        }
        if (ViewModel.ExtensionViewNodes.Count == 0)
        {
            ExtensionViewTreeHost.Children.Add(new TextBlock
            {
                Text = LocText("No extension view rendered yet.", "Nie wyrenderowano jeszcze widoku rozszerzenia.", "Noch keine Erweiterungsansicht gerendert."),
                Foreground = BrushFromHex("#a9a9b1"),
                FontSize = 12,
                TextWrapping = TextWrapping.Wrap,
            });
            return;
        }

        var fgBrush = BrushFromHex(ViewModel.ForegroundHex);
        var mutedBrush = BrushFromHex("#a9a9b1");
        var accentBrush = BrushFromHex(ViewModel.AccentHex);
        var cardBg = BrushFromHex(ViewModel.PaneBackgroundHex);

        foreach (BrulionViewTreeNode node in ViewModel.ExtensionViewNodes)
        {
            var indent = new Thickness(node.IndentPixels, 0, 0, 0);
            if (node.IsDivider)
            {
                ExtensionViewTreeHost.Children.Add(new Microsoft.UI.Xaml.Shapes.Rectangle
                {
                    Height = 1,
                    Fill = BrushFromHex("#2f2f37"),
                    Margin = new Thickness(node.IndentPixels, 4, 0, 4),
                });
                continue;
            }
            if (node.IsHeading)
            {
                ExtensionViewTreeHost.Children.Add(new TextBlock
                {
                    Text = node.DisplayLabel,
                    Foreground = fgBrush,
                    FontSize = 16,
                    FontWeight = Microsoft.UI.Text.FontWeights.SemiBold,
                    Margin = indent,
                });
                continue;
            }
            if (node.IsBadge)
            {
                ExtensionViewTreeHost.Children.Add(new Border
                {
                    Background = cardBg,
                    CornerRadius = new CornerRadius(6),
                    Padding = new Thickness(8, 4, 8, 4),
                    Margin = indent,
                    Child = new TextBlock { Text = node.DisplayLabel, Foreground = accentBrush, FontSize = 12 },
                });
                continue;
            }
            if (node.IsButton)
            {
                var btn = new Button
                {
                    Content = node.DisplayLabel,
                    Margin = indent,
                    Tag = node,
                };
                AutomationProperties.SetAutomationId(btn, node.AutomationId);
                AutomationProperties.SetName(btn, node.DisplayLabel);
                btn.Click += (_, _) =>
                {
                    if (ViewModel.IsAppLocked) return;
                    if (node.Kind == BrulionViewTreeNodeKind.Open && !string.IsNullOrWhiteSpace(node.Target))
                    {
                        _ = ViewModel.ActivateExtensionViewLink(node.Target);
                        SyncActiveDestinationView();
                    }
                    else
                    {
                        _ = ViewModel.InvokeExtensionViewAction(node.ExtId, node.ActionId, node.ArgsJson);
                    }
                    SyncDomainPanelDetails();
                    SyncStatusBanners();
                };
                ExtensionViewTreeHost.Children.Add(btn);
                continue;
            }
            if (node.IsLink)
            {
                var linkBtn = new HyperlinkButton
                {
                    Content = node.DisplayLabel,
                    Margin = indent,
                };
                AutomationProperties.SetAutomationId(linkBtn, node.AutomationId);
                AutomationProperties.SetName(linkBtn, node.DisplayLabel);
                linkBtn.Click += (_, _) =>
                {
                    if (ViewModel.IsAppLocked) return;
                    BrulionRpcResponse lr = ViewModel.ActivateExtensionViewLink(node.Target);
                    if (lr.IsOk && !node.Target.Contains(':', StringComparison.Ordinal))
                    {
                        SyncActiveDestinationView();
                    }
                    SyncDomainPanelDetails();
                    SyncStatusBanners();
                };
                ExtensionViewTreeHost.Children.Add(linkBtn);
                continue;
            }
            if (node.IsToggle)
            {
                var toggle = new ToggleSwitch
                {
                    Header = node.DisplayLabel,
                    IsOn = ViewModel.ExtensionViewToggles.TryGetValue(node.Id, out bool curOn) ? curOn : node.Checked,
                    Margin = indent,
                };
                AutomationProperties.SetAutomationId(toggle, node.AutomationId);
                AutomationProperties.SetName(toggle, node.DisplayLabel);
                toggle.Toggled += (_, _) =>
                {
                    if (ViewModel.IsAppLocked) return;
                    ViewModel.ToggleExtensionViewControl(node.Id, toggle.IsOn);
                    if (!string.IsNullOrWhiteSpace(node.ActionId))
                    {
                        _ = ViewModel.InvokeExtensionViewAction(node.ExtId, node.ActionId, toggle.IsOn ? "true" : "false");
                        SyncStatusBanners();
                    }
                };
                ExtensionViewTreeHost.Children.Add(toggle);
                continue;
            }
            if (node.IsInput)
            {
                var box = new TextBox
                {
                    Header = node.DisplayLabel,
                    PlaceholderText = node.Placeholder,
                    Text = ViewModel.ExtensionViewInputs.TryGetValue(node.Id, out string? curVal) ? curVal : node.Value,
                    Margin = indent,
                };
                AutomationProperties.SetAutomationId(box, node.AutomationId);
                AutomationProperties.SetName(box, node.DisplayLabel);
                box.TextChanged += (_, _) =>
                {
                    if (ViewModel.IsAppLocked) return;
                    ViewModel.SetExtensionViewInput(node.Id, box.Text);
                };
                ExtensionViewTreeHost.Children.Add(box);
                continue;
            }

            ExtensionViewTreeHost.Children.Add(new TextBlock
            {
                Text = node.DisplayLabel,
                Foreground = node.Kind == BrulionViewTreeNodeKind.Empty ? mutedBrush : fgBrush,
                FontSize = 13,
                TextWrapping = TextWrapping.Wrap,
                Margin = indent,
            });
        }
    }

    private void CanvasZoomOutButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked) return;
        ViewModel.CanvasZoomBy(-BrulionViewportState.ZoomStep);
        RenderCanvasInteractiveSurface();
    }

    private void CanvasZoomInButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked) return;
        ViewModel.CanvasZoomBy(BrulionViewportState.ZoomStep);
        RenderCanvasInteractiveSurface();
    }

    private void CanvasResetViewportButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked) return;
        ViewModel.CanvasResetViewport();
        RenderCanvasInteractiveSurface();
    }

    private void CanvasPanLeftButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked) return;
        ViewModel.CanvasPanBy(-40, 0);
        RenderCanvasInteractiveSurface();
    }

    private void CanvasPanRightButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked) return;
        ViewModel.CanvasPanBy(40, 0);
        RenderCanvasInteractiveSurface();
    }

    private void CanvasPanUpButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked) return;
        ViewModel.CanvasPanBy(0, -40);
        RenderCanvasInteractiveSurface();
    }

    private void CanvasPanDownButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked) return;
        ViewModel.CanvasPanBy(0, 40);
        RenderCanvasInteractiveSurface();
    }

    private void CanvasAddNodeButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked) return;
        string text = CanvasAddNodeBox.Text.Trim();
        if (string.IsNullOrEmpty(text)) return;
        string kind = text.EndsWith(".md", StringComparison.OrdinalIgnoreCase) ? "file" : "text";
        double offset = (ViewModel.CanvasNodes.Count % 6) * 28.0;
        if (ViewModel.AddCanvasNode(kind, text, 40 + offset, 40 + offset))
        {
            CanvasAddNodeBox.Text = string.Empty;
        }
        SyncDomainPanelDetails();
        SyncStatusBanners();
    }

    private void CanvasMoveSelectedButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked) return;
        _ = ViewModel.NudgeSelectedCanvasNode(24, 24);
        SyncDomainPanelDetails();
    }

    private void CanvasDeleteSelectedButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked) return;
        _ = ViewModel.DeleteCanvasNode(ViewModel.SelectedCanvasNodeId);
        SyncDomainPanelDetails();
    }

    private void CanvasActivateSelectedButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked || string.IsNullOrWhiteSpace(ViewModel.SelectedCanvasNodeId)) return;
        BrulionRpcResponse resp = ViewModel.ActivateCanvasNode(ViewModel.SelectedCanvasNodeId);
        if (resp.IsOk && ViewModel.ActiveDestinationKind == BrulionDestinationKind.Page)
        {
            SyncActiveDestinationView();
        }
        SyncDomainPanelDetails();
        SyncStatusBanners();
    }

    private void CanvasSaveButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked) return;
        _ = ViewModel.SaveActiveCanvas();
        SyncDomainPanelDetails();
        SyncStatusBanners();
    }

    private void CanvasInteractiveSurface_PointerPressed(object sender, Microsoft.UI.Xaml.Input.PointerRoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked) return;
        Point pt = e.GetCurrentPoint(CanvasInteractiveSurface).Position;
        _ = ViewModel.HitTestAndSelectCanvasNode(pt.X, pt.Y);
        RenderCanvasInteractiveSurface();
    }

    private void CanvasInteractiveSurface_DoubleTapped(object sender, Microsoft.UI.Xaml.Input.DoubleTappedRoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked) return;
        Point pt = e.GetPosition(CanvasInteractiveSurface);
        BrulionCanvasNodeModel? hit = ViewModel.HitTestAndSelectCanvasNode(pt.X, pt.Y);
        if (hit is not null)
        {
            _ = ViewModel.ActivateCanvasNode(hit.Id);
            if (ViewModel.ActiveDestinationKind == BrulionDestinationKind.Page)
            {
                SyncActiveDestinationView();
            }
            SyncDomainPanelDetails();
            SyncStatusBanners();
        }
    }

    private void CanvasInteractiveSurface_PointerWheelChanged(object sender, Microsoft.UI.Xaml.Input.PointerRoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked) return;
        int delta = e.GetCurrentPoint(CanvasInteractiveSurface).Properties.MouseWheelDelta;
        ViewModel.CanvasZoomBy(delta > 0 ? BrulionViewportState.ZoomStep : -BrulionViewportState.ZoomStep);
        RenderCanvasInteractiveSurface();
    }

    private void CanvasNodesList_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (ViewModel.IsAppLocked) return;
        if (CanvasNodesList.SelectedItem is BrulionCanvasNodeModel node)
        {
            ViewModel.SelectCanvasNode(node.Id);
            RenderCanvasInteractiveSurface();
        }
    }

    private void CanvasNodesList_DoubleTapped(object sender, Microsoft.UI.Xaml.Input.DoubleTappedRoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked) return;
        if (CanvasNodesList.SelectedItem is BrulionCanvasNodeModel node)
        {
            _ = ViewModel.ActivateCanvasNode(node.Id);
            if (ViewModel.ActiveDestinationKind == BrulionDestinationKind.Page)
            {
                SyncActiveDestinationView();
            }
            SyncDomainPanelDetails();
            SyncStatusBanners();
        }
    }

    private void GraphZoomOutButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked) return;
        ViewModel.GraphZoomBy(-BrulionViewportState.ZoomStep);
        RenderGraphInteractiveSurface();
    }

    private void GraphZoomInButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked) return;
        ViewModel.GraphZoomBy(BrulionViewportState.ZoomStep);
        RenderGraphInteractiveSurface();
    }

    private void GraphResetViewportButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked) return;
        ViewModel.GraphResetViewport();
        RenderGraphInteractiveSurface();
    }

    private void GraphActivateNodeButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked || string.IsNullOrWhiteSpace(ViewModel.SelectedGraphNodeId)) return;
        _ = ViewModel.ActivateGraphNode(ViewModel.SelectedGraphNodeId);
        SyncActiveDestinationView();
        SyncStatusBanners();
    }

    private void GraphInteractiveSurface_PointerPressed(object sender, Microsoft.UI.Xaml.Input.PointerRoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked) return;
        Point pt = e.GetCurrentPoint(GraphInteractiveSurface).Position;
        _ = ViewModel.HitTestAndSelectGraphNode(pt.X, pt.Y);
        RenderGraphInteractiveSurface();
    }

    private void GraphInteractiveSurface_DoubleTapped(object sender, Microsoft.UI.Xaml.Input.DoubleTappedRoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked) return;
        Point pt = e.GetPosition(GraphInteractiveSurface);
        BrulionGraphLayoutNode? hit = ViewModel.HitTestAndSelectGraphNode(pt.X, pt.Y);
        if (hit is not null)
        {
            _ = ViewModel.ActivateGraphNode(hit.Id);
            SyncActiveDestinationView();
            SyncStatusBanners();
        }
    }

    private void GraphInteractiveSurface_PointerWheelChanged(object sender, Microsoft.UI.Xaml.Input.PointerRoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked) return;
        int delta = e.GetCurrentPoint(GraphInteractiveSurface).Properties.MouseWheelDelta;
        ViewModel.GraphZoomBy(delta > 0 ? BrulionViewportState.ZoomStep : -BrulionViewportState.ZoomStep);
        RenderGraphInteractiveSurface();
    }

    private void GraphNodesList_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (GraphNodesList.SelectedItem is BrulionGraphNodeModel node && !string.IsNullOrWhiteSpace(node.Id))
        {
            GraphNodesList.SelectedItem = null;
            _ = ViewModel.ActivateGraphNode(node.Id);
            SyncActiveDestinationView();
            SyncStatusBanners();
        }
    }

    private void ExtensionRenderViewButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked) return;
        BrulionExtensionContributionModel? contrib = ViewModel.ExtensionContributions.FirstOrDefault();
        string extId = !string.IsNullOrWhiteSpace(ViewModel.ActiveExtensionViewExtId)
            ? ViewModel.ActiveExtensionViewExtId
            : contrib?.ExtId ?? "nawyki";
        string viewId = !string.IsNullOrWhiteSpace(ViewModel.ActiveExtensionViewId)
            ? ViewModel.ActiveExtensionViewId
            : "overview";
        _ = ViewModel.RenderExtensionView(extId, viewId);
        SyncDomainPanelDetails();
        SyncStatusBanners();
    }

    private void ExtensionViewActionButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked) return;
        string cmd = ExtensionViewActionBox.Text.Trim();
        if (string.IsNullOrEmpty(cmd)) return;
        string extId = !string.IsNullOrWhiteSpace(ViewModel.ActiveExtensionViewExtId)
            ? ViewModel.ActiveExtensionViewExtId
            : ViewModel.ExtensionContributions.FirstOrDefault()?.ExtId ?? "nawyki";
        _ = ViewModel.InvokeExtensionViewAction(extId, cmd);
        SyncDomainPanelDetails();
        SyncStatusBanners();
    }

    private void CodeDiffFilePicker_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (ViewModel.IsAppLocked) return;
        if (CodeDiffFilePicker.SelectedItem is BrulionDiffFile file)
        {
            ViewModel.SelectCodeDiffFile(file.DisplayPath);
        }
    }

    private void PtyOpenButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked) return;
        _ = ViewModel.OpenPtySession();
        SyncDomainPanelDetails();
        SyncStatusBanners();
    }

    private void PtyReadButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked) return;
        _ = ViewModel.ReadCodePty();
        SyncDomainPanelDetails();
        SyncStatusBanners();
    }

    private void PtyResizeButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked) return;
        _ = ViewModel.ResizePtySession(120, 36);
        SyncDomainPanelDetails();
        SyncStatusBanners();
    }

    private void PtyCloseButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked) return;
        _ = ViewModel.ClosePtySession();
        SyncDomainPanelDetails();
        SyncStatusBanners();
    }

    private void PtySendButton_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsAppLocked) return;
        string data = PtyInputBox.Text;
        if (string.IsNullOrEmpty(data)) return;
        string line = data.EndsWith('\n') ? data : data + "\n";
        BrulionRpcResponse resp = ViewModel.SendPtyInput(line);
        if (resp.IsOk)
        {
            PtyInputBox.Text = string.Empty;
        }
        SyncDomainPanelDetails();
        SyncStatusBanners();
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
        BrulionDrawingDocument doc = ViewModel.DrawingBoard;
        doc.BackgroundHex = ViewModel.PaneBackgroundHex;
        doc.StrokeColor = ViewModel.AccentHex;

        List<BrulionStrokePoint>? activePoints = null;
        Point dragStart = default;
        bool isDragging = false;
        Point lastDragPoint = default;

        var surfaceBrush = BrushFromHex(ViewModel.PaneBackgroundHex);
        var accentBrush = BrushFromHex(ViewModel.AccentHex);

        var canvas = new Canvas
        {
            Width = 560,
            Height = 320,
            Background = surfaceBrush,
        };
        AutomationProperties.SetAutomationId(canvas, "aux.drawing.canvas");
        AutomationProperties.SetName(canvas, ViewModel.GetAuxiliaryAutomationName(BrulionAuxiliaryView.DrawingBoard));

        void RedrawBoard()
        {
            canvas.Children.Clear();
            foreach (BrulionDrawingElement el in doc.Elements)
            {
                bool selected = string.Equals(el.Id, doc.SelectedElementId, StringComparison.Ordinal);
                var strokeBrush = BrushFromHex(el.StrokeColor);
                var fillBrush = string.Equals(el.BackgroundColor, "transparent", StringComparison.OrdinalIgnoreCase)
                    ? null
                    : BrushFromHex(el.BackgroundColor);
                double sw = selected ? el.StrokeWidth + 1.5 : el.StrokeWidth;

                switch (el.Kind)
                {
                    case BrulionDrawingElementKind.Freedraw:
                    {
                        var poly = new Polyline { Stroke = strokeBrush, StrokeThickness = sw };
                        foreach (BrulionDrawingPoint pt in el.Points)
                        {
                            poly.Points.Add(new Point(el.X + pt.X, el.Y + pt.Y));
                        }
                        canvas.Children.Add(poly);
                        break;
                    }
                    case BrulionDrawingElementKind.Rectangle:
                    {
                        var rect = new Microsoft.UI.Xaml.Shapes.Rectangle
                        {
                            Width = Math.Max(4.0, el.Width),
                            Height = Math.Max(4.0, el.Height),
                            Stroke = strokeBrush,
                            StrokeThickness = sw,
                            Fill = fillBrush,
                        };
                        Canvas.SetLeft(rect, el.X);
                        Canvas.SetTop(rect, el.Y);
                        canvas.Children.Add(rect);
                        break;
                    }
                    case BrulionDrawingElementKind.Ellipse:
                    {
                        var ell = new Ellipse
                        {
                            Width = Math.Max(4.0, el.Width),
                            Height = Math.Max(4.0, el.Height),
                            Stroke = strokeBrush,
                            StrokeThickness = sw,
                            Fill = fillBrush,
                        };
                        Canvas.SetLeft(ell, el.X);
                        Canvas.SetTop(ell, el.Y);
                        canvas.Children.Add(ell);
                        break;
                    }
                    case BrulionDrawingElementKind.Arrow:
                    case BrulionDrawingElementKind.Line:
                    {
                        double x1 = el.Points.Count > 0 ? el.X + el.Points[0].X : el.X;
                        double y1 = el.Points.Count > 0 ? el.Y + el.Points[0].Y : el.Y;
                        double x2 = el.Points.Count > 1 ? el.X + el.Points[^1].X : el.X + el.Width;
                        double y2 = el.Points.Count > 1 ? el.Y + el.Points[^1].Y : el.Y + el.Height;
                        canvas.Children.Add(new Line
                        {
                            X1 = x1,
                            Y1 = y1,
                            X2 = x2,
                            Y2 = y2,
                            Stroke = strokeBrush,
                            StrokeThickness = sw,
                        });
                        break;
                    }
                    case BrulionDrawingElementKind.Text:
                    {
                        var tb = new TextBlock
                        {
                            Text = el.Text,
                            Foreground = strokeBrush,
                            FontSize = 15,
                        };
                        Canvas.SetLeft(tb, el.X);
                        Canvas.SetTop(tb, el.Y);
                        canvas.Children.Add(tb);
                        break;
                    }
                }
            }
        }

        var toolPicker = new ComboBox
        {
            MinWidth = 120,
            SelectedIndex = 1,
        };
        toolPicker.Items.Add("Select");
        toolPicker.Items.Add("Pen");
        toolPicker.Items.Add("Rect");
        toolPicker.Items.Add("Ellipse");
        toolPicker.Items.Add("Arrow");
        toolPicker.Items.Add("Text");
        ApplyControlAccessibility(toolPicker, "aux.drawing.toolPicker");
        toolPicker.SelectionChanged += (_, _) =>
        {
            doc.ActiveTool = toolPicker.SelectedIndex switch
            {
                0 => BrulionDrawingTool.Select,
                2 => BrulionDrawingTool.Rect,
                3 => BrulionDrawingTool.Ellipse,
                4 => BrulionDrawingTool.Arrow,
                5 => BrulionDrawingTool.Text,
                _ => BrulionDrawingTool.Pen,
            };
        };

        var labelBox = new TextBox
        {
            Width = 140,
            PlaceholderText = ViewModel.GetControlLabel("aux.drawing.textInput"),
        };
        ApplyControlAccessibility(labelBox, "aux.drawing.textInput");

        var undoBtn = new Button { Content = ViewModel.GetControlLabel("aux.drawing.undoButton") };
        ApplyControlAccessibility(undoBtn, "aux.drawing.undoButton");
        undoBtn.Click += (_, _) => { _ = doc.Undo(); RedrawBoard(); };

        var redoBtn = new Button { Content = ViewModel.GetControlLabel("aux.drawing.redoButton") };
        ApplyControlAccessibility(redoBtn, "aux.drawing.redoButton");
        redoBtn.Click += (_, _) => { _ = doc.Redo(); RedrawBoard(); };

        var deleteBtn = new Button { Content = ViewModel.GetControlLabel("aux.drawing.deleteButton") };
        ApplyControlAccessibility(deleteBtn, "aux.drawing.deleteButton");
        deleteBtn.Click += (_, _) => { _ = doc.DeleteSelected(); RedrawBoard(); };

        var swatchRow = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 4 };
        IReadOnlyList<string> palette = ViewModel.IsDarkTheme
            ? BrulionDrawingPalette.Nocny2Swatches
            : BrulionDrawingPalette.Papier2Swatches;
        foreach (string hex in palette)
        {
            var swatchBtn = new Button
            {
                Width = 24,
                Height = 24,
                Padding = new Thickness(0),
                Background = BrushFromHex(hex),
                Tag = hex,
            };
            AutomationProperties.SetAutomationId(swatchBtn, $"aux.drawing.swatch.{hex.TrimStart('#')}");
            AutomationProperties.SetName(swatchBtn, $"Stroke color {hex}");
            swatchBtn.Click += (_, _) => { doc.StrokeColor = hex; };
            swatchRow.Children.Add(swatchBtn);
        }

        var toolbar = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 6 };
        toolbar.Children.Add(toolPicker);
        toolbar.Children.Add(labelBox);
        toolbar.Children.Add(undoBtn);
        toolbar.Children.Add(redoBtn);
        toolbar.Children.Add(deleteBtn);

        canvas.PointerPressed += (_, args) =>
        {
            Point pt = args.GetCurrentPoint(canvas).Position;
            dragStart = pt;
            lastDragPoint = pt;
            isDragging = true;

            switch (doc.ActiveTool)
            {
                case BrulionDrawingTool.Select:
                    _ = doc.SelectElementAt(pt.X, pt.Y);
                    RedrawBoard();
                    break;
                case BrulionDrawingTool.Pen:
                    activePoints = [new BrulionStrokePoint(pt.X, pt.Y)];
                    break;
                case BrulionDrawingTool.Text:
                    string text = string.IsNullOrWhiteSpace(labelBox.Text) ? "Note" : labelBox.Text.Trim();
                    _ = doc.AddText(pt.X, pt.Y, text);
                    isDragging = false;
                    RedrawBoard();
                    break;
            }
        };

        canvas.PointerMoved += (_, args) =>
        {
            if (!isDragging) return;
            Point pt = args.GetCurrentPoint(canvas).Position;
            if (doc.ActiveTool == BrulionDrawingTool.Pen && activePoints is not null)
            {
                activePoints.Add(new BrulionStrokePoint(pt.X, pt.Y));
            }
            else if (doc.ActiveTool == BrulionDrawingTool.Select && doc.SelectedElement is not null)
            {
                _ = doc.MoveSelected(pt.X - lastDragPoint.X, pt.Y - lastDragPoint.Y);
                lastDragPoint = pt;
                RedrawBoard();
            }
        };

        canvas.PointerReleased += (_, args) =>
        {
            if (!isDragging) return;
            isDragging = false;
            Point endPt = args.GetCurrentPoint(canvas).Position;
            switch (doc.ActiveTool)
            {
                case BrulionDrawingTool.Pen when activePoints is { Count: > 0 }:
                    _ = doc.AddFreehandStroke(activePoints);
                    activePoints = null;
                    break;
                case BrulionDrawingTool.Rect:
                    _ = doc.AddRect(dragStart.X, dragStart.Y, endPt.X - dragStart.X, endPt.Y - dragStart.Y);
                    break;
                case BrulionDrawingTool.Ellipse:
                    _ = doc.AddEllipse(dragStart.X, dragStart.Y, endPt.X - dragStart.X, endPt.Y - dragStart.Y);
                    break;
                case BrulionDrawingTool.Arrow:
                    _ = doc.AddArrow(dragStart.X, dragStart.Y, endPt.X, endPt.Y);
                    break;
            }
            RedrawBoard();
        };

        var rootPanel = new StackPanel { Spacing = 8 };
        rootPanel.Children.Add(toolbar);
        rootPanel.Children.Add(swatchRow);
        rootPanel.Children.Add(new Border
        {
            BorderBrush = accentBrush,
            BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(6),
            Child = canvas,
        });
        RedrawBoard();

        var dialog = new ContentDialog
        {
            Title = ViewModel.GetAuxiliaryTitle(BrulionAuxiliaryView.DrawingBoard),
            Content = rootPanel,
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
            if (result == ContentDialogResult.Primary && doc.Elements.Count > 0)
            {
                _ = ViewModel.SaveDrawingBoard("WinUISketch.drawing.json");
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
