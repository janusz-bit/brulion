using System;
using System.Collections.Generic;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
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
        AppWindow.Closing += MainWindow_Closing;
        Closed += MainWindow_Closed;
    }

    private void MainWindow_Closing(AppWindow sender, AppWindowClosingEventArgs args)
    {
        BrulionRpcResponse closeDecision = ViewModel.TrayAndQuit.RequestWindowClose("main", forceDiscard: false);
        if (closeDecision.IsOk
            && closeDecision.ExtractResultJson()?.Contains("NeedsConfirmation", StringComparison.Ordinal) == true)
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

    private void SyncFailClosedBanner()
    {
        FailClosedInfoBar.IsOpen = !string.IsNullOrEmpty(ViewModel.LastFailClosedNotice);
    }

    private void NavView_SelectionChanged(NavigationView sender, NavigationViewSelectionChangedEventArgs args)
    {
        if (args.IsSettingsSelected)
        {
            _ = ViewModel.NavigateTo(BrulionDestinationKind.Settings);
            SyncFailClosedBanner();
            return;
        }
        if (args.SelectedItemContainer?.Tag is string tag
            && BrulionRegistries.TryParseDestination(tag, out BrulionDestinationDescriptor desc))
        {
            _ = ViewModel.NavigateTo(desc.Kind);
            _ = ViewModel.PollEvents();
            SyncFailClosedBanner();
        }
    }

    private void SettingsSectionList_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (SettingsSectionList.SelectedItem is ListBoxItem { Tag: string tag })
        {
            foreach (BrulionSettingsSectionDescriptor desc in BrulionRegistries.SettingsSections)
            {
                if (string.Equals(desc.Id, tag, StringComparison.OrdinalIgnoreCase))
                {
                    _ = ViewModel.SelectSettingsSection(desc.Section);
                    SyncFailClosedBanner();
                    return;
                }
            }
        }
    }

    private async void AuxiliaryButton_Click(object sender, RoutedEventArgs e)
    {
        if (sender is not Button { Tag: string tag })
        {
            return;
        }
        if (!Enum.TryParse(tag, out BrulionAuxiliaryView view))
        {
            return;
        }

        BrulionRpcResponse resp = ViewModel.OpenAuxiliary(view);
        SyncFailClosedBanner();

        BrulionAuxiliaryDescriptor desc = BrulionRegistries.GetAuxiliary(view);
        if (view == BrulionAuxiliaryView.DrawingBoard)
        {
            await ShowDrawingBoardDialogAsync(desc);
            ViewModel.CloseAuxiliary();
            return;
        }

        var dialog = new ContentDialog
        {
            Title = desc.Title,
            Content = $"{desc.Description}\n\n{resp.Json}",
            CloseButtonText = ViewModel.LocalizedString("common.close"),
            XamlRoot = RootGrid.XamlRoot,
        };
        _ = await dialog.ShowAsync();
        ViewModel.CloseAuxiliary();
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
            Title = desc.Title,
            Content = canvas,
            PrimaryButtonText = ViewModel.LocalizedString("common.save"),
            CloseButtonText = ViewModel.LocalizedString("common.close"),
            XamlRoot = RootGrid.XamlRoot,
        };
        ContentDialogResult result = await dialog.ShowAsync();
        if (result == ContentDialogResult.Primary && strokes.Count > 0)
        {
            _ = ViewModel.Auxiliary.SaveStrokes("WinUISketch.drawing.json", ViewModel.SurfaceBackgroundHex, strokes);
        }
    }

    private void SaveButton_Click(object sender, RoutedEventArgs e)
    {
        _ = ViewModel.SaveActivePage();
        _ = ViewModel.PollEvents();
    }

    private void NewNoteButton_Click(object sender, RoutedEventArgs e)
    {
        string path = $"Note-{DateTime.UtcNow:yyyyMMdd-HHmmss}.md";
        _ = ViewModel.CreatePage(path, "# New Note\n\n");
        _ = ViewModel.NavigateTo(BrulionDestinationKind.Page, path);
        _ = ViewModel.PollEvents();
    }

    private void JournalButton_Click(object sender, RoutedEventArgs e)
    {
        _ = ViewModel.OpenJournal(DateTime.UtcNow.ToString("yyyy-MM-dd"));
        _ = ViewModel.PollEvents();
    }

    private void FocusModeButton_Click(object sender, RoutedEventArgs e)
    {
        _ = ViewModel.ToggleFocusMode();
    }

    private void ThemeButton_Click(object sender, RoutedEventArgs e)
    {
        ViewModel.IsDarkTheme = !ViewModel.IsDarkTheme;
        RootGrid.RequestedTheme = ViewModel.IsDarkTheme ? ElementTheme.Dark : ElementTheme.Light;
    }

    private void LocaleCombo_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (LocaleCombo.SelectedItem is ComboBoxItem { Tag: string locale })
        {
            _ = ViewModel.SetLocale(locale);
        }
    }

    private void SearchBox_KeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (e.Key == VirtualKey.Enter)
        {
            _ = ViewModel.Search(ViewModel.SearchQuery);
        }
    }

    private void QuickSwitcherAccelerator_Invoked(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        SearchBox.Focus(FocusState.Programmatic);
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
        _ = ViewModel.NavigateTo(BrulionDestinationKind.Search);
        SearchBox.Focus(FocusState.Programmatic);
        args.Handled = true;
    }

    private void FocusModeAccelerator_Invoked(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        _ = ViewModel.ToggleFocusMode();
        args.Handled = true;
    }
}
