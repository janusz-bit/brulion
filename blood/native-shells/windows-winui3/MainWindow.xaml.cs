using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Windows.System;

namespace Brulion.WinUI;

public sealed partial class MainWindow : Window
{
    public BrulionViewModel ViewModel { get; }

    public MainWindow()
    {
        ViewModel = BrulionViewModel.CreateInMemory(BrulionPlatform.Windows);
        ViewModel.CreateVault("/brulion-winui3");
        ViewModel.CreatePage(
            "Welcome.md",
            "# Brulion WinUI 3\n\n- [ ] Verify Nocny 2 design tokens\n- [ ] Keep E2EE delegated to audited Rust FFI\n");
        _ = ViewModel.VerifyCryptoTcb();
        _ = ViewModel.PollEvents();

        InitializeComponent();
        Closed += MainWindow_Closed;
    }

    private void MainWindow_Closed(object sender, WindowEventArgs args)
    {
        ViewModel.Dispose();
    }

    private void NavView_SelectionChanged(NavigationView sender, NavigationViewSelectionChangedEventArgs args)
    {
        if (args.IsSettingsSelected)
        {
            ViewModel.ActiveDestination = "Settings";
            return;
        }
        if (args.SelectedItemContainer?.Tag is string tag)
        {
            ViewModel.ActiveDestination = tag;
            if (tag == "Journal")
            {
                _ = ViewModel.OpenJournal("2026-12-26");
                _ = ViewModel.PollEvents();
            }
        }
    }

    private void SaveButton_Click(object sender, RoutedEventArgs e)
    {
        _ = ViewModel.SaveActivePage();
        _ = ViewModel.PollEvents();
    }

    private void JournalButton_Click(object sender, RoutedEventArgs e)
    {
        _ = ViewModel.OpenJournal("2026-12-26");
        _ = ViewModel.PollEvents();
    }

    private void ThemeButton_Click(object sender, RoutedEventArgs e)
    {
        ViewModel.IsDarkTheme = !ViewModel.IsDarkTheme;
    }

    private void SearchBox_KeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (e.Key == VirtualKey.Enter)
        {
            _ = ViewModel.Search(ViewModel.SearchQuery);
        }
    }
}
