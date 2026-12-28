using System;
using System.Collections.Generic;

namespace Brulion.WinUI;

/// <summary>All 21 canonical Brulion top-level destinations matching <c>DestinationKind</c>.</summary>
public enum BrulionDestinationKind
{
    Journal,
    Calendar,
    Tasks,
    Flashcards,
    Habits,
    Gym,
    Canvas,
    Bases,
    AllPages,
    Tags,
    Graph,
    Search,
    Attachments,
    Agents,
    Projects,
    Extensions,
    Extension,
    Settings,
    Page,
    Pdf,
    WebViewer,
}

/// <summary>All 6 canonical auxiliary views and dialogs.</summary>
public enum BrulionAuxiliaryView
{
    StartView,
    IntroView,
    DrawingBoard,
    ScanView,
    BackupsView,
    LogsView,
}

/// <summary>All 20 canonical settings sections matching <c>SettingsSectionId</c>.</summary>
public enum BrulionSettingsSectionId
{
    Appearance,
    Editor,
    Layout,
    Shortcuts,
    Language,
    Vault,
    Sync,
    Ai,
    Media,
    Security,
    Reminders,
    Backups,
    System,
    About,
    Integrations,
    Automation,
    Io,
    Publish,
    Extensions,
    Android,
}

/// <summary>Normative descriptor for one top-level destination with UIA metadata.</summary>
public sealed record BrulionDestinationDescriptor(
    BrulionDestinationKind Kind,
    string Id,
    string DefaultTitle,
    string I18nKey,
    string PrimaryBackingCall,
    string IconSymbol,
    string AutomationId,
    string AutomationName,
    bool ShowInPrimaryRail);

/// <summary>Normative descriptor for one auxiliary view/dialog with UIA metadata.</summary>
public sealed record BrulionAuxiliaryDescriptor(
    BrulionAuxiliaryView View,
    string Id,
    string Title,
    string Description,
    string AutomationId,
    string AutomationName,
    bool UsesFailClosedRuntime);

/// <summary>Normative descriptor for one settings section with UIA metadata.</summary>
public sealed record BrulionSettingsSectionDescriptor(
    BrulionSettingsSectionId Section,
    string Id,
    string Title,
    string Description,
    string AutomationId,
    string AutomationName,
    bool IsAndroidOnly,
    string PlatformNote);

/// <summary>Keyboard accelerator metadata exposed by the WinUI 3 shell.</summary>
public sealed record BrulionShortcutDescriptor(
    string ActionId,
    string Accelerator,
    string Description,
    string AutomationId);

/// <summary>Canonical registries for all 21 destinations, 6 auxiliary views, and 20 settings sections.</summary>
public static class BrulionRegistries
{
    public const int ExpectedDestinationCount = 21;
    public const int ExpectedAuxiliaryCount = 6;
    public const int ExpectedSettingsSectionCount = 20;

    public static readonly IReadOnlyList<BrulionDestinationDescriptor> Destinations =
    [
        new(BrulionDestinationKind.Journal, "journal", "Journal", "nav.journal", "journal.dayPage", "Calendar", "nav.journal", "Journal destination", true),
        new(BrulionDestinationKind.Calendar, "calendar", "Calendar", "nav.calendar", "calendar.range", "CalendarDay", "nav.calendar", "Calendar destination", true),
        new(BrulionDestinationKind.Tasks, "tasks", "Tasks", "nav.tasks", "tasks.list", "Accept", "nav.tasks", "Tasks destination", true),
        new(BrulionDestinationKind.Flashcards, "flashcards", "Flashcards", "nav.flashcards", "flashcards.due", "Library", "nav.flashcards", "Flashcards destination", true),
        new(BrulionDestinationKind.Habits, "habits", "Habits", "nav.habits", "habits.summary", "OutlineStar", "nav.habits", "Habits destination", true),
        new(BrulionDestinationKind.Gym, "gym", "Gym", "nav.gym", "gym.summary", "Play", "nav.gym", "Gym destination", true),
        new(BrulionDestinationKind.Canvas, "canvas", "Canvas", "nav.canvas", "canvas.list", "Edit", "nav.canvas", "Canvas destination", true),
        new(BrulionDestinationKind.Bases, "bases", "Bases", "nav.bases", "bases.list", "ViewAll", "nav.bases", "Bases destination", true),
        new(BrulionDestinationKind.AllPages, "allPages", "All pages", "nav.all_pages", "pages.listMeta", "AllApps", "nav.allPages", "All pages destination", true),
        new(BrulionDestinationKind.Tags, "tags", "Tags", "nav.tags", "tags.list", "Tag", "nav.tags", "Tags destination", true),
        new(BrulionDestinationKind.Graph, "graph", "Graph", "nav.graph", "graph.data", "Globe", "nav.graph", "Graph destination", true),
        new(BrulionDestinationKind.Search, "search", "Search", "nav.search", "search.query", "Find", "nav.search", "Search destination", true),
        new(BrulionDestinationKind.Attachments, "attachments", "Attachments", "nav.attachments", "attachments.list", "Attach", "nav.attachments", "Attachments destination", true),
        new(BrulionDestinationKind.Agents, "agents", "Agents", "nav.agents", "agents.list", "People", "nav.agents", "Agents destination", true),
        new(BrulionDestinationKind.Projects, "projects", "Projects", "nav.projects", "projects.list", "Folder", "nav.projects", "Projects destination", true),
        new(BrulionDestinationKind.Extensions, "extensions", "Extensions", "nav.extensions", "extensions.list", "Manage", "nav.extensions", "Extensions destination", true),
        new(BrulionDestinationKind.Extension, "extension", "Extension", "nav.extension", "extensions.contributions", "Page", "nav.extension", "Active extension destination", false),
        new(BrulionDestinationKind.Settings, "settings", "Settings", "nav.settings", "settings.get", "Setting", "nav.settings", "Settings destination", false),
        new(BrulionDestinationKind.Page, "page", "Page", "nav.page", "page.read", "Document", "nav.page", "Note editor destination", true),
        new(BrulionDestinationKind.Pdf, "pdf", "PDF", "nav.pdf", "pdf_inspect", "Page2", "nav.pdf", "PDF viewer destination", true),
        new(BrulionDestinationKind.WebViewer, "webViewer", "Web viewer", "nav.web_viewer", "webpicture_download", "World", "nav.webViewer", "Web viewer destination", true),
    ];

    public static readonly IReadOnlyList<BrulionAuxiliaryDescriptor> AuxiliaryViews =
    [
        new(BrulionAuxiliaryView.StartView, "StartView", "Start", "Open or create a vault and inspect engine status.", "aux.start", "Start view dialog", false),
        new(BrulionAuxiliaryView.IntroView, "IntroView", "Introduction", "Quick onboarding tour and localization preview.", "aux.intro", "Introduction dialog", false),
        new(BrulionAuxiliaryView.DrawingBoard, "DrawingBoard", "Drawing board", "Create and persist vector strokes via drawing.save/read.", "aux.drawing", "Drawing board dialog", false),
        new(BrulionAuxiliaryView.ScanView, "ScanView", "Document scan", "Document corner detection and PDF export (fail-closed host codec).", "aux.scan", "Document scan dialog", true),
        new(BrulionAuxiliaryView.BackupsView, "BackupsView", "Backups", "Create and inspect local vault backup snapshots.", "aux.backups", "Backups dialog", false),
        new(BrulionAuxiliaryView.LogsView, "LogsView", "Diagnostic logs", "Inspect, append, and clear structured engine logs.", "aux.logs", "Diagnostic logs dialog", false),
    ];

    public static readonly IReadOnlyList<BrulionSettingsSectionDescriptor> SettingsSections =
    [
        new(BrulionSettingsSectionId.Appearance, "appearance", "Appearance", "Nocny 2 / Papier 2 theme and CSS tokens.", "settings.appearance", "Appearance settings", false, "Supported on Windows"),
        new(BrulionSettingsSectionId.Editor, "editor", "Editor", "Markdown editor, typography, and Vim mode.", "settings.editor", "Editor settings", false, "Supported on Windows"),
        new(BrulionSettingsSectionId.Layout, "layout", "Layout", "Pane widths, sidebar, inspector, and Focus Mode.", "settings.layout", "Layout settings", false, "Supported on Windows"),
        new(BrulionSettingsSectionId.Shortcuts, "shortcuts", "Shortcuts", "Keyboard accelerators and hotkey overrides.", "settings.shortcuts", "Shortcuts settings", false, "Supported on Windows"),
        new(BrulionSettingsSectionId.Language, "language", "Language", "English, Polish, and German UI localization.", "settings.language", "Language settings", false, "Supported on Windows"),
        new(BrulionSettingsSectionId.Vault, "vault", "Vault", "Vault path, config, and storage status.", "settings.vault", "Vault settings", false, "Supported on Windows"),
        new(BrulionSettingsSectionId.Sync, "sync", "Sync", "Local sync configuration and TLS transport status.", "settings.sync", "Sync settings", false, "Config local; network sync requires audited Rust TLS"),
        new(BrulionSettingsSectionId.Ai, "ai", "AI", "AI provider configuration and local model status.", "settings.ai", "AI settings", false, "Config local; inference requires host LLM runtime"),
        new(BrulionSettingsSectionId.Media, "media", "Media", "Speech, transcription, and media model status.", "settings.media", "Media settings", false, "Status local; STT requires host runtime"),
        new(BrulionSettingsSectionId.Security, "security", "Security", "App Lock and E2EE status (fail-closed Rust FFI).", "settings.security", "Security settings", false, "Crypto TCB delegated strictly to audited Rust FFI"),
        new(BrulionSettingsSectionId.Reminders, "reminders", "Reminders", "Vault + CalDAV alarm reconciliation and redaction.", "settings.reminders", "Reminders settings", false, "Supported on Windows tray notifications"),
        new(BrulionSettingsSectionId.Backups, "backups", "Backups", "Automatic and manual vault backup snapshots.", "settings.backups", "Backups settings", false, "Supported on Windows"),
        new(BrulionSettingsSectionId.System, "system", "System", "Close-to-tray, startup theme, and desktop preferences.", "settings.system", "System settings", false, "Supported on Windows"),
        new(BrulionSettingsSectionId.About, "about", "About", "Blood engine version, ABI, and build status.", "settings.about", "About settings", false, "Supported on Windows"),
        new(BrulionSettingsSectionId.Integrations, "integrations", "Integrations", "GitHub, CalDAV, and Syncthing configurations.", "settings.integrations", "Integrations settings", false, "Config local; remote ops require audited Rust TLS"),
        new(BrulionSettingsSectionId.Automation, "automation", "Automation", "Rules, schedules, webhooks, and URI actions.", "settings.automation", "Automation settings", false, "Supported on Windows"),
        new(BrulionSettingsSectionId.Io, "io", "Import & export", "Supported Markdown/CSV/HTML formats and export plans.", "settings.io", "Import and export settings", false, "Supported on Windows"),
        new(BrulionSettingsSectionId.Publish, "publish", "Publish", "Published static targets and preview status.", "settings.publish", "Publish settings", false, "Local publish works; remote push requires audited Rust TLS"),
        new(BrulionSettingsSectionId.Extensions, "extensions", "Extensions", "Installed Luau/WASM extensions and contributions.", "settings.extensions", "Extensions settings", false, "Listing local; bytecode execution requires host sandbox VM"),
        new(BrulionSettingsSectionId.Android, "android", "Android", "Android-only controls (FLAG_SECURE, exact alarm channel, widgets).", "settings.android", "Android settings (Android-only on Windows)", true, "Android-only: not applicable on Windows WinUI 3."),
    ];

    public static readonly IReadOnlyList<BrulionShortcutDescriptor> Shortcuts =
    [
        new("command.palette", "Ctrl+K", "Open quick switcher / command palette", "shortcut.quickSwitcher"),
        new("page.new", "Ctrl+N", "Create a new note", "shortcut.newNote"),
        new("page.save", "Ctrl+S", "Save the active note", "shortcut.saveNote"),
        new("search.open", "Ctrl+Shift+F", "Search the vault", "shortcut.search"),
        new("shell.focus_mode", "F11", "Toggle Focus Mode", "shortcut.focusMode"),
    ];

    private static readonly Dictionary<BrulionDestinationKind, BrulionDestinationDescriptor> DestByKind = BuildDestByKind();
    private static readonly Dictionary<string, BrulionDestinationDescriptor> DestById = BuildDestById();
    private static readonly Dictionary<BrulionAuxiliaryView, BrulionAuxiliaryDescriptor> AuxByView = BuildAuxByView();
    private static readonly Dictionary<BrulionSettingsSectionId, BrulionSettingsSectionDescriptor> SettingsById = BuildSettingsById();

    public static BrulionDestinationDescriptor GetDestination(BrulionDestinationKind kind) => DestByKind[kind];

    public static bool TryParseDestination(string? id, out BrulionDestinationDescriptor descriptor)
    {
        if (string.IsNullOrWhiteSpace(id))
        {
            descriptor = DestByKind[BrulionDestinationKind.Page];
            return false;
        }
        return DestById.TryGetValue(id, out descriptor!);
    }

    public static BrulionAuxiliaryDescriptor GetAuxiliary(BrulionAuxiliaryView view) => AuxByView[view];

    public static BrulionSettingsSectionDescriptor GetSettingsSection(BrulionSettingsSectionId section) =>
        SettingsById[section];

    private static Dictionary<BrulionDestinationKind, BrulionDestinationDescriptor> BuildDestByKind()
    {
        var map = new Dictionary<BrulionDestinationKind, BrulionDestinationDescriptor>(Destinations.Count);
        foreach (BrulionDestinationDescriptor item in Destinations)
        {
            map[item.Kind] = item;
        }
        return map;
    }

    private static Dictionary<string, BrulionDestinationDescriptor> BuildDestById()
    {
        var map = new Dictionary<string, BrulionDestinationDescriptor>(Destinations.Count, StringComparer.OrdinalIgnoreCase);
        foreach (BrulionDestinationDescriptor item in Destinations)
        {
            map[item.Id] = item;
        }
        return map;
    }

    private static Dictionary<BrulionAuxiliaryView, BrulionAuxiliaryDescriptor> BuildAuxByView()
    {
        var map = new Dictionary<BrulionAuxiliaryView, BrulionAuxiliaryDescriptor>(AuxiliaryViews.Count);
        foreach (BrulionAuxiliaryDescriptor item in AuxiliaryViews)
        {
            map[item.View] = item;
        }
        return map;
    }

    private static Dictionary<BrulionSettingsSectionId, BrulionSettingsSectionDescriptor> BuildSettingsById()
    {
        var map = new Dictionary<BrulionSettingsSectionId, BrulionSettingsSectionDescriptor>(SettingsSections.Count);
        foreach (BrulionSettingsSectionDescriptor item in SettingsSections)
        {
            map[item.Section] = item;
        }
        return map;
    }
}
