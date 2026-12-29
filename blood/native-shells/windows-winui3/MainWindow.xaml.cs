using System;
using System.Collections.Generic;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;
using Windows.Foundation;
using Windows.System;
using Windows.UI;

namespace Brulion.WinUI;

public sealed partial class MainWindow : Window
{
    private ContentDialog? _activeDialog;
    private bool _initialized;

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
        ApplyLocalizedUiAndAccessibility();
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

    private void SyncStatusBanners()
    {
        FailClosedInfoBar.IsOpen = !string.IsNullOrEmpty(ViewModel.LastFailClosedNotice);
        StatusAnnouncementInfoBar.IsOpen = !string.IsNullOrEmpty(ViewModel.LiveAnnouncementText);
    }

    private void SyncAppLockOverlay()
    {
        bool locked = ViewModel.IsAppLocked;
        AppLockCoverOverlay.Visibility = locked ? Visibility.Visible : Visibility.Collapsed;
        NavView.Visibility = locked ? Visibility.Collapsed : Visibility.Visible;
        if (locked)
        {
            AppLockPinBox.Password = string.Empty;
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
            _ => EditorBox,
        };
        if (target is not null && target.Visibility == Visibility.Visible)
        {
            _ = target.Focus(FocusState.Programmatic);
        }
    }

    private void ApplyLocalizedUiAndAccessibility()
    {
        // Root landmarks & live banners
        ApplyControlAccessibility(RootGrid, "shell.root");
        ApplyControlAccessibility(NavView, "shell.nav");
        ApplyControlAccessibility(StatusBarGrid, "shell.statusBar");
        ApplyControlAccessibility(StatusDestinationText, "status.destination");
        ApplyControlAccessibility(StatusMessageText, "status.message");
        ApplyControlAccessibility(PageTreeText, "pane.pageTree");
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

        // Search, Editor, Toolbar, Close-to-tray, and App Lock inputs
        SearchBoxLabel.Text = ViewModel.LocalizedString("common.search");
        SearchBox.PlaceholderText = ViewModel.GetControlLabel("pane.searchBox");
        ApplyControlAccessibility(SearchBox, "pane.searchBox");

        EditorHeaderText.Text = ViewModel.GetControlLabel("editor.body");
        ApplyControlAccessibility(EditorBox, "editor.body");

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

        // All 21 NavigationView destinations (menu + footer Settings)
        foreach (object item in NavView.MenuItems)
        {
            ApplyDestinationItemLocalization(item as NavigationViewItem);
        }
        foreach (object item in NavView.FooterMenuItems)
        {
            ApplyDestinationItemLocalization(item as NavigationViewItem);
        }

        // All 6 auxiliary dialog buttons
        ApplyAuxiliaryButtonLocalization(AuxStartButton, BrulionAuxiliaryView.StartView);
        ApplyAuxiliaryButtonLocalization(AuxIntroButton, BrulionAuxiliaryView.IntroView);
        ApplyAuxiliaryButtonLocalization(AuxDrawingButton, BrulionAuxiliaryView.DrawingBoard);
        ApplyAuxiliaryButtonLocalization(AuxScanButton, BrulionAuxiliaryView.ScanView);
        ApplyAuxiliaryButtonLocalization(AuxBackupsButton, BrulionAuxiliaryView.BackupsView);
        ApplyAuxiliaryButtonLocalization(AuxLogsButton, BrulionAuxiliaryView.LogsView);

        // All 20 Settings sections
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
            SyncStatusBanners();
            return;
        }
        if (args.SelectedItemContainer?.Tag is string tag
            && BrulionRegistries.TryParseDestination(tag, out BrulionDestinationDescriptor desc))
        {
            _ = ViewModel.NavigateTo(desc.Kind);
            _ = ViewModel.PollEvents();
            SyncStatusBanners();
        }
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

        BrulionRpcResponse resp = ViewModel.OpenAuxiliary(view);
        SyncStatusBanners();

        BrulionAuxiliaryDescriptor desc = BrulionRegistries.GetAuxiliary(view);
        if (view == BrulionAuxiliaryView.DrawingBoard)
        {
            await ShowDrawingBoardDialogAsync(desc);
            ViewModel.CloseAuxiliary();
            RestoreFocusToTarget(ViewModel.FocusTargetAutomationId);
            return;
        }

        var dialog = new ContentDialog
        {
            Title = ViewModel.GetAuxiliaryTitle(view),
            Content = $"{desc.Description}\n\n{resp.Json}",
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

    private async System.Threading.Tasks.Task ShowDrawingBoardDialogAsync(BrulionAuxiliaryDescriptor desc)
    {
        var strokes = new List<BrulionDrawingStroke>();
        List<BrulionStrokePoint>? activePoints = null;
        Polyline? activeLine = null;
        var accentBrush = new SolidColorBrush(Color.FromArgb(255, 0xff, 0x7a, 0x66));
        var surfaceBrush = new SolidColorBrush(Color.FromArgb(255, 0x0e, 0x0e, 0x11));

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
                    BrulionThemeTokens.Nocny2Accent,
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
        RootGrid.RequestedTheme = ViewModel.IsDarkTheme ? ElementTheme.Dark : ElementTheme.Light;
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
