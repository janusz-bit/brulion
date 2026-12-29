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

/// <summary>Trilingual localized display text and UIA accessibility metadata for a control.</summary>
public sealed record BrulionLocalizedText(string En, string Pl, string De)
{
    public string ForLocale(string? locale) => BrulionRegistries.NormalizeLocale(locale) switch
    {
        "pl" => Pl,
        "de" => De,
        _ => En,
    };
}

/// <summary>Localized label, UIA AutomationProperties.Name, and HelpText for one interactive control.</summary>
public sealed record BrulionLocalizedControlCopy(
    string AutomationId,
    BrulionLocalizedText Label,
    BrulionLocalizedText AutomationName,
    BrulionLocalizedText HelpText);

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

/// <summary>Canonical registries for all 21 destinations, 6 auxiliary views, 20 settings sections, and EN/PL/DE UIA strings.</summary>
public static class BrulionRegistries
{
    public const int ExpectedDestinationCount = 21;
    public const int ExpectedAuxiliaryCount = 6;
    public const int ExpectedSettingsSectionCount = 20;
    public const int ExpectedShortcutCount = 6;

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
        new(BrulionAuxiliaryView.StartView, "StartView", "Start", "Open or create a notebook and inspect engine status.", "aux.start", "Start view dialog", false),
        new(BrulionAuxiliaryView.IntroView, "IntroView", "Introduction", "Quick onboarding tour and localization preview.", "aux.intro", "Introduction dialog", false),
        new(BrulionAuxiliaryView.DrawingBoard, "DrawingBoard", "Drawing board", "Create and persist vector strokes via drawing.save/read.", "aux.drawing", "Drawing board dialog", false),
        new(BrulionAuxiliaryView.ScanView, "ScanView", "Document scan", "Document corner detection and PDF export (fail-closed host codec).", "aux.scan", "Document scan dialog", true),
        new(BrulionAuxiliaryView.BackupsView, "BackupsView", "Backups", "Create, inspect, and restore local notebook backup snapshots.", "aux.backups", "Backups dialog", false),
        new(BrulionAuxiliaryView.LogsView, "LogsView", "Diagnostic logs", "Inspect, append, and clear structured engine logs.", "aux.logs", "Diagnostic logs dialog", false),
    ];

    public static readonly IReadOnlyList<BrulionSettingsSectionDescriptor> SettingsSections =
    [
        new(BrulionSettingsSectionId.Appearance, "appearance", "Appearance", "Nocny 2 / Papier 2 theme and CSS tokens.", "settings.appearance", "Appearance settings", false, "Supported on Windows"),
        new(BrulionSettingsSectionId.Editor, "editor", "Editor", "Markdown editor, typography, and Vim mode.", "settings.editor", "Editor settings", false, "Supported on Windows"),
        new(BrulionSettingsSectionId.Layout, "layout", "Layout", "Pane widths, sidebar, inspector, and Focus mode.", "settings.layout", "Layout settings", false, "Supported on Windows"),
        new(BrulionSettingsSectionId.Shortcuts, "shortcuts", "Keyboard shortcuts", "Keyboard accelerators and hotkey overrides.", "settings.shortcuts", "Shortcuts settings", false, "Supported on Windows"),
        new(BrulionSettingsSectionId.Language, "language", "Language", "English, Polish, and German UI localization.", "settings.language", "Language settings", false, "Supported on Windows"),
        new(BrulionSettingsSectionId.Vault, "vault", "Notebook", "Notebook path, config, and storage status.", "settings.vault", "Vault settings", false, "Supported on Windows"),
        new(BrulionSettingsSectionId.Sync, "sync", "Sync", "Local sync configuration and TLS transport status.", "settings.sync", "Sync settings", false, "Config local; network sync requires audited Rust TLS"),
        new(BrulionSettingsSectionId.Ai, "ai", "AI assistant", "AI provider configuration and local model status.", "settings.ai", "AI settings", false, "Config local; inference requires host LLM runtime"),
        new(BrulionSettingsSectionId.Media, "media", "Attachments & speech", "Speech, transcription, and media model status.", "settings.media", "Media settings", false, "Status local; STT requires host runtime"),
        new(BrulionSettingsSectionId.Security, "security", "Security", "App lock and E2EE status (fail-closed Rust FFI).", "settings.security", "Security settings", false, "Crypto TCB delegated strictly to audited Rust FFI"),
        new(BrulionSettingsSectionId.Reminders, "reminders", "Reminders", "Notebook + CalDAV alarm reconciliation and redaction.", "settings.reminders", "Reminders settings", false, "Supported on Windows tray notifications"),
        new(BrulionSettingsSectionId.Backups, "backups", "Backups", "Automatic and manual notebook backup snapshots.", "settings.backups", "Backups settings", false, "Supported on Windows"),
        new(BrulionSettingsSectionId.System, "system", "Application", "Close-to-tray, startup theme, and desktop preferences.", "settings.system", "System settings", false, "Supported on Windows"),
        new(BrulionSettingsSectionId.About, "about", "About", "Blood engine version, ABI, and build status.", "settings.about", "About settings", false, "Supported on Windows"),
        new(BrulionSettingsSectionId.Integrations, "integrations", "Integrations", "GitHub, CalDAV, and Syncthing configurations.", "settings.integrations", "Integrations settings", false, "Config local; remote ops require audited Rust TLS"),
        new(BrulionSettingsSectionId.Automation, "automation", "Automation", "Rules, schedules, webhooks, and URI actions.", "settings.automation", "Automation settings", false, "Supported on Windows"),
        new(BrulionSettingsSectionId.Io, "io", "Import / export", "Supported Markdown/CSV/HTML formats and export plans.", "settings.io", "Import and export settings", false, "Supported on Windows"),
        new(BrulionSettingsSectionId.Publish, "publish", "Publish", "Published static targets and preview status.", "settings.publish", "Publish settings", false, "Local publish works; remote push requires audited Rust TLS"),
        new(BrulionSettingsSectionId.Extensions, "extensions", "Extensions", "Installed Luau/WASM extensions and contributions.", "settings.extensions", "Extensions settings", false, "Listing local; bytecode execution requires host sandbox VM"),
        new(BrulionSettingsSectionId.Android, "android", "Android (Android-only)", "Android-only controls (FLAG_SECURE, exact alarm channel, widgets).", "settings.android", "Android settings (Android-only on Windows)", true, "Android-only: not applicable on Windows WinUI 3."),
    ];

    public static readonly IReadOnlyList<BrulionShortcutDescriptor> Shortcuts =
    [
        new("command.palette", "Ctrl+K", "Open quick switcher / command palette", "shortcut.quickSwitcher"),
        new("page.new", "Ctrl+N", "Create a new note", "shortcut.newNote"),
        new("page.save", "Ctrl+S", "Save the active note", "shortcut.saveNote"),
        new("search.open", "Ctrl+Shift+F", "Search the vault", "shortcut.search"),
        new("shell.focus_mode", "F11", "Toggle focus mode", "shortcut.focusMode"),
        new("overlay.dismiss", "Escape", "Dismiss open dialog, command palette, or focus mode", "shortcut.dismissOverlay"),
    ];

    private static readonly Dictionary<BrulionDestinationKind, BrulionLocalizedText> DestinationLabels = new()
    {
        [BrulionDestinationKind.Journal] = new("Journal", "Dziennik", "Tagebuch"),
        [BrulionDestinationKind.Calendar] = new("Calendar", "Kalendarz", "Kalender"),
        [BrulionDestinationKind.Tasks] = new("Tasks", "Zadania", "Aufgaben"),
        [BrulionDestinationKind.Flashcards] = new("Flashcards", "Fiszki", "Lernkarten"),
        [BrulionDestinationKind.Habits] = new("Habits", "Nawyki", "Gewohnheiten"),
        [BrulionDestinationKind.Gym] = new("Gym", "Siłownia", "Training"),
        [BrulionDestinationKind.Canvas] = new("Canvas", "Tablica", "Canvas"),
        [BrulionDestinationKind.Bases] = new("Bases", "Bazy", "Datenbanken"),
        [BrulionDestinationKind.AllPages] = new("All pages", "Wszystkie strony", "Alle Seiten"),
        [BrulionDestinationKind.Tags] = new("Tags", "Tagi", "Schlagwörter"),
        [BrulionDestinationKind.Graph] = new("Graph", "Graf", "Graph"),
        [BrulionDestinationKind.Search] = new("Search", "Szukaj", "Suchen"),
        [BrulionDestinationKind.Attachments] = new("Attachments", "Załączniki", "Anhänge"),
        [BrulionDestinationKind.Agents] = new("Agents", "Agenci", "Agenten"),
        [BrulionDestinationKind.Projects] = new("Projects", "Projekty", "Projekte"),
        [BrulionDestinationKind.Extensions] = new("Extensions", "Rozszerzenia", "Erweiterungen"),
        [BrulionDestinationKind.Extension] = new("Extension", "Rozszerzenie", "Erweiterung"),
        [BrulionDestinationKind.Settings] = new("Settings", "Ustawienia", "Einstellungen"),
        [BrulionDestinationKind.Page] = new("Page", "Strona", "Seite"),
        [BrulionDestinationKind.Pdf] = new("PDF", "PDF", "PDF"),
        [BrulionDestinationKind.WebViewer] = new("Web viewer", "Przeglądarka", "Webansicht"),
    };

    private static readonly Dictionary<BrulionDestinationKind, BrulionLocalizedText> DestinationHelpTexts = new()
    {
        [BrulionDestinationKind.Journal] = new("Open daily journal notes", "Otwórz notatki dziennika", "Tagesnotizen öffnen"),
        [BrulionDestinationKind.Calendar] = new("Open calendar and dated events", "Otwórz kalendarz i wydarzenia", "Kalender und Termine öffnen"),
        [BrulionDestinationKind.Tasks] = new("Open task list across the notebook", "Otwórz listę zadań w notatniku", "Aufgabenliste des Notizbuchs öffnen"),
        [BrulionDestinationKind.Flashcards] = new("Review spaced-repetition flashcards", "Powtarzaj fiszki w systemie powtórek", "Lernkarten wiederholen"),
        [BrulionDestinationKind.Habits] = new("Track daily and weekly habits", "Śledź codzienne i tygodniowe nawyki", "Tägliche und wöchentliche Gewohnheiten verfolgen"),
        [BrulionDestinationKind.Gym] = new("Log workout plans, sets, and body weight", "Zapisuj treningi, serie i masę ciała", "Trainingspläne, Sätze und Gewicht erfassen"),
        [BrulionDestinationKind.Canvas] = new("Open visual JSON Canvas boards", "Otwórz wizualne tablice JSON Canvas", "Visuelle JSON-Canvas-Tafeln öffnen"),
        [BrulionDestinationKind.Bases] = new("Open structured database views", "Otwórz widoki baz danych", "Strukturierte Datenbankansichten öffnen"),
        [BrulionDestinationKind.AllPages] = new("Browse all pages in the notebook", "Przeglądaj wszystkie strony w notatniku", "Alle Seiten im Notizbuch durchsuchen"),
        [BrulionDestinationKind.Tags] = new("Browse canonical notebook tags", "Przeglądaj tagi notatnika", "Schlagwörter des Notizbuchs durchsuchen"),
        [BrulionDestinationKind.Graph] = new("Explore wikilink connections between notes", "Przeglądaj połączenia między notatkami", "Verknüpfungen zwischen Notizen erkunden"),
        [BrulionDestinationKind.Search] = new("Search across all unlocked notes", "Szukaj we wszystkich odblokowanych notatkach", "Alle entsperrten Notizen durchsuchen"),
        [BrulionDestinationKind.Attachments] = new("Browse notebook files and media attachments", "Przeglądaj pliki i załączniki notatnika", "Dateien und Anhänge durchsuchen"),
        [BrulionDestinationKind.Agents] = new("Open AI agent threads and projects", "Otwórz wątki agentów AI i projekty", "KI-Agenten-Threads und Projekte öffnen"),
        [BrulionDestinationKind.Projects] = new("Manage code projects and workspaces", "Zarządzaj projektami kodu i przestrzeniami", "Code-Projekte und Arbeitsbereiche verwalten"),
        [BrulionDestinationKind.Extensions] = new("Manage Luau and WebAssembly extensions", "Zarządzaj rozszerzeniami Luau i WebAssembly", "Luau- und WebAssembly-Erweiterungen verwalten"),
        [BrulionDestinationKind.Extension] = new("Open the active extension view", "Otwórz widok aktywnego rozszerzenia", "Aktive Erweiterungsansicht öffnen"),
        [BrulionDestinationKind.Settings] = new("Open application and notebook settings", "Otwórz ustawienia aplikacji i notatnika", "Anwendungs- und Notizbucheinstellungen öffnen"),
        [BrulionDestinationKind.Page] = new("Edit the active Markdown note", "Edytuj aktywną notatkę Markdown", "Aktive Markdown-Notiz bearbeiten"),
        [BrulionDestinationKind.Pdf] = new("Inspect PDF documents and outlines", "Przeglądaj dokumenty PDF i spis treści", "PDF-Dokumente und Gliederungen prüfen"),
        [BrulionDestinationKind.WebViewer] = new("Inspect external web viewer media boundaries", "Sprawdź granice zewnętrznej przeglądarki sieciowej", "Grenzen der externen Webansicht prüfen"),
    };

    private static readonly Dictionary<BrulionAuxiliaryView, (BrulionLocalizedText Title, BrulionLocalizedText AutoName, BrulionLocalizedText Help)> AuxiliaryLocalized = new()
    {
        [BrulionAuxiliaryView.StartView] = (
            new("Start", "Start", "Start"),
            new("Start view dialog", "Okno startowe", "Startansicht-Dialog"),
            new("Open or create a notebook and inspect engine status", "Otwórz lub utwórz notatnik i sprawdź stan silnika", "Notizbuch öffnen oder erstellen und Engine-Status prüfen")),
        [BrulionAuxiliaryView.IntroView] = (
            new("Introduction", "Wprowadzenie", "Einführung"),
            new("Introduction dialog", "Okno wprowadzenia", "Einführungsdialog"),
            new("Open onboarding overview and localization preview", "Otwórz przewodnik startowy i podgląd języka", "Einführungsübersicht und Sprachvorschau öffnen")),
        [BrulionAuxiliaryView.DrawingBoard] = (
            new("Drawing board", "Tablica rysowania", "Zeichenbrett"),
            new("Drawing board dialog", "Okno tablicy rysowania", "Zeichenbrett-Dialog"),
            new("Draw and save vector sketches in the notebook", "Rysuj i zapisuj szkice wektorowe w notatniku", "Vektorskizzen zeichnen und im Notizbuch speichern")),
        [BrulionAuxiliaryView.ScanView] = (
            new("Document scan", "Skanowanie dokumentów", "Dokumentenscan"),
            new("Document scan dialog", "Okno skanowania dokumentów", "Dokumentenscan-Dialog"),
            new("Detect document corners and export scanned pages to PDF", "Wykryj narożniki dokumentu i wyeksportuj skan do PDF", "Dokumentecken erkennen und als PDF exportieren")),
        [BrulionAuxiliaryView.BackupsView] = (
            new("Backups", "Kopie zapasowe", "Sicherungen"),
            new("Backups dialog", "Okno kopii zapasowych", "Sicherungen-Dialog"),
            new("Create, inspect, and restore local notebook backups", "Twórz, przeglądaj i przywracaj lokalne kopie zapasowe", "Lokale Sicherungen erstellen, prüfen und wiederherstellen")),
        [BrulionAuxiliaryView.LogsView] = (
            new("Diagnostic logs", "Dziennik diagnostyczny", "Diagnoseprotokolle"),
            new("Diagnostic logs dialog", "Okno dziennika diagnostycznego", "Diagnoseprotokolle-Dialog"),
            new("Inspect and clear structured engine diagnostic logs", "Przeglądaj i wyczyść dziennik diagnostyczny silnika", "Strukturierte Diagnoseprotokolle prüfen und leeren")),
    };

    private static readonly Dictionary<BrulionSettingsSectionId, BrulionLocalizedText> SettingsSectionTitles = new()
    {
        [BrulionSettingsSectionId.Appearance] = new("Appearance", "Wygląd", "Aussehen"),
        [BrulionSettingsSectionId.Editor] = new("Editor", "Edytor", "Editor"),
        [BrulionSettingsSectionId.Layout] = new("Layout", "Układ", "Layout"),
        [BrulionSettingsSectionId.Shortcuts] = new("Keyboard shortcuts", "Skróty klawiszowe", "Tastenkürzel"),
        [BrulionSettingsSectionId.Language] = new("Language", "Język", "Sprache"),
        [BrulionSettingsSectionId.Vault] = new("Notebook", "Brulion", "Notizbuch"),
        [BrulionSettingsSectionId.Sync] = new("Sync", "Synchronizacja", "Synchronisierung"),
        [BrulionSettingsSectionId.Ai] = new("AI assistant", "Asystent AI", "KI-Assistent"),
        [BrulionSettingsSectionId.Media] = new("Attachments & speech", "Załączniki i mowa", "Anhänge & Sprache"),
        [BrulionSettingsSectionId.Security] = new("Security", "Bezpieczeństwo", "Sicherheit"),
        [BrulionSettingsSectionId.Reminders] = new("Reminders", "Przypomnienia", "Erinnerungen"),
        [BrulionSettingsSectionId.Backups] = new("Backups", "Kopie zapasowe", "Sicherungen"),
        [BrulionSettingsSectionId.System] = new("Application", "Aplikacja", "Anwendung"),
        [BrulionSettingsSectionId.About] = new("About", "O aplikacji", "Über"),
        [BrulionSettingsSectionId.Integrations] = new("Integrations", "Integracje", "Integrationen"),
        [BrulionSettingsSectionId.Automation] = new("Automation", "Automatyzacja", "Automatisierung"),
        [BrulionSettingsSectionId.Io] = new("Import / export", "Import i eksport", "Import & Export"),
        [BrulionSettingsSectionId.Publish] = new("Publish", "Publikacja", "Veröffentlichen"),
        [BrulionSettingsSectionId.Extensions] = new("Extensions", "Rozszerzenia", "Erweiterungen"),
        [BrulionSettingsSectionId.Android] = new("Android (Android-only)", "Android (tylko Android)", "Android (nur Android)"),
    };

    private static readonly Dictionary<string, BrulionLocalizedControlCopy> ControlCatalog = BuildControlCatalog();

    private static readonly Dictionary<BrulionDestinationKind, BrulionDestinationDescriptor> DestByKind = BuildDestByKind();
    private static readonly Dictionary<string, BrulionDestinationDescriptor> DestById = BuildDestById();
    private static readonly Dictionary<BrulionAuxiliaryView, BrulionAuxiliaryDescriptor> AuxByView = BuildAuxByView();
    private static readonly Dictionary<BrulionSettingsSectionId, BrulionSettingsSectionDescriptor> SettingsById = BuildSettingsById();

    public static string NormalizeLocale(string? locale)
    {
        if (string.IsNullOrWhiteSpace(locale))
        {
            return "en";
        }
        string trimmed = locale.Trim().ToLowerInvariant();
        if (trimmed.StartsWith("pl", StringComparison.Ordinal))
        {
            return "pl";
        }
        if (trimmed.StartsWith("de", StringComparison.Ordinal))
        {
            return "de";
        }
        return "en";
    }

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

    public static string GetLocalizedDestinationTitle(BrulionDestinationKind kind, string? locale) =>
        DestinationLabels[kind].ForLocale(locale);

    public static string GetLocalizedDestinationAutomationName(BrulionDestinationKind kind, string? locale)
    {
        string title = GetLocalizedDestinationTitle(kind, locale);
        return NormalizeLocale(locale) switch
        {
            "pl" => $"{title} — widok",
            "de" => $"{title} — Ansicht",
            _ => kind == BrulionDestinationKind.Page
                ? "Note editor destination"
                : kind == BrulionDestinationKind.Extension
                    ? "Active extension destination"
                    : kind == BrulionDestinationKind.Pdf
                        ? "PDF viewer destination"
                        : $"{title} destination",
        };
    }

    public static string GetLocalizedDestinationHelpText(BrulionDestinationKind kind, string? locale) =>
        DestinationHelpTexts[kind].ForLocale(locale);

    public static string GetLocalizedAuxiliaryTitle(BrulionAuxiliaryView view, string? locale) =>
        AuxiliaryLocalized[view].Title.ForLocale(locale);

    public static string GetLocalizedAuxiliaryAutomationName(BrulionAuxiliaryView view, string? locale) =>
        AuxiliaryLocalized[view].AutoName.ForLocale(locale);

    public static string GetLocalizedAuxiliaryHelpText(BrulionAuxiliaryView view, string? locale) =>
        AuxiliaryLocalized[view].Help.ForLocale(locale);

    public static string GetLocalizedSettingsSectionTitle(BrulionSettingsSectionId section, string? locale) =>
        SettingsSectionTitles[section].ForLocale(locale);

    public static string GetLocalizedSettingsSectionAutomationName(BrulionSettingsSectionId section, string? locale)
    {
        string title = GetLocalizedSettingsSectionTitle(section, locale);
        return NormalizeLocale(locale) switch
        {
            "pl" => $"Ustawienia: {title}",
            "de" => $"Einstellungen: {title}",
            _ => GetSettingsSection(section).AutomationName,
        };
    }

    public static bool TryGetControlCopy(string automationId, out BrulionLocalizedControlCopy copy) =>
        ControlCatalog.TryGetValue(automationId, out copy!);

    public static string GetLocalizedControlLabel(string automationId, string? locale) =>
        ControlCatalog.TryGetValue(automationId, out BrulionLocalizedControlCopy? copy)
            ? copy.Label.ForLocale(locale)
            : automationId;

    public static string GetLocalizedControlAutomationName(string automationId, string? locale) =>
        ControlCatalog.TryGetValue(automationId, out BrulionLocalizedControlCopy? copy)
            ? copy.AutomationName.ForLocale(locale)
            : automationId;

    public static string GetLocalizedControlHelpText(string automationId, string? locale) =>
        ControlCatalog.TryGetValue(automationId, out BrulionLocalizedControlCopy? copy)
            ? copy.HelpText.ForLocale(locale)
            : string.Empty;

    public static IReadOnlyCollection<string> RegisteredControlAutomationIds => ControlCatalog.Keys;

    private static Dictionary<string, BrulionLocalizedControlCopy> BuildControlCatalog()
    {
        BrulionLocalizedControlCopy[] entries =
        [
            new("shell.root",
                new("Brulion", "Brulion", "Brulion"),
                new("Brulion WinUI 3 shell", "Powłoka Brulion WinUI 3", "Brulion WinUI-3-Oberfläche"),
                new("Main Brulion desktop window", "Główne okno aplikacji Brulion", "Hauptfenster von Brulion")),
            new("shell.nav",
                new("Navigation", "Nawigacja", "Navigation"),
                new("Primary navigation", "Nawigacja główna", "Hauptnavigation"),
                new("Switch between Brulion views", "Przełączaj widoki Bruliona", "Zwischen Brulion-Ansichten wechseln")),
            new("shell.statusBar",
                new("Status bar", "Pasek stanu", "Statusleiste"),
                new("Status bar", "Pasek stanu", "Statusleiste"),
                new("Shows active theme, destination, and status", "Pokazuje aktywny motyw, widok i stan", "Zeigt Design, Ansicht und Status")),
            new("pane.searchBox",
                new("Search vault (Ctrl+Shift+F)…", "Szukaj w notatniku (Ctrl+Shift+F)…", "Notizbuch durchsuchen (Ctrl+Shift+F)…"),
                new("Vault search input", "Pole wyszukiwania w notatniku", "Suchfeld im Notizbuch"),
                new("Type a search query and press Enter, or press Escape to return to the editor", "Wpisz zapytanie i naciśnij Enter albo Escape, aby wrócić do edytora", "Suchbegriff eingeben und Eingabe drücken oder Escape zum Editor")),
            new("pane.pageTree",
                new("Pages", "Strony", "Seiten"),
                new("Vault page tree", "Drzewo stron notatnika", "Seitenbaum des Notizbuchs"),
                new("Lists folders and notes in the open notebook", "Wyświetla foldery i notatki w otwartym notatniku", "Zeigt Ordner und Notizen im geöffneten Notizbuch")),
            new("editor.body",
                new("Note editor", "Edytor notatki", "Notizeditor"),
                new("Markdown note editor", "Edytor notatki Markdown", "Markdown-Notizeditor"),
                new("Edit Markdown content for the active note; press Ctrl+S to save", "Edytuj treść Markdown aktywnej notatki; naciśnij Ctrl+S, aby zapisać", "Markdown-Inhalt der aktiven Notiz bearbeiten; Ctrl+S zum Speichern")),
            new("action.save",
                new("Save (Ctrl+S)", "Zapisz (Ctrl+S)", "Speichern (Ctrl+S)"),
                new("Save active note", "Zapisz aktywną notatkę", "Aktive Notiz speichern"),
                new("Save pending edits to the active note (Ctrl+S)", "Zapisz niezapisane zmiany w aktywnej notatce (Ctrl+S)", "Ungespeicherte Änderungen speichern (Ctrl+S)")),
            new("action.newNote",
                new("New (Ctrl+N)", "Nowa (Ctrl+N)", "Neu (Ctrl+N)"),
                new("Create new note", "Utwórz nową notatkę", "Neue Notiz erstellen"),
                new("Flush unsaved changes and create a new Markdown note (Ctrl+N)", "Zapisz bieżące zmiany i utwórz nową notatkę (Ctrl+N)", "Änderungen sichern und neue Notiz erstellen (Ctrl+N)")),
            new("action.journalToday",
                new("Today", "Dziś", "Heute"),
                new("Open today's journal", "Otwórz dzisiejszy dziennik", "Heutiges Tagebuch öffnen"),
                new("Open today's daily journal page", "Otwórz stronę dzisiejszego dziennika", "Heutige Tagebuchseite öffnen")),
            new("action.focusMode",
                new("Focus (F11)", "Skupienie (F11)", "Fokus (F11)"),
                new("Toggle focus mode", "Przełącz tryb skupienia", "Fokusmodus umschalten"),
                new("Toggle distraction-free focus mode (F11)", "Przełącz tryb skupienia bez rozpraszaczy (F11)", "Ablenkungsfreien Fokusmodus umschalten (F11)")),
            new("action.toggleTheme",
                new("Theme", "Motyw", "Design"),
                new("Toggle Nocny 2 and Papier 2 theme", "Przełącz motyw Nocny 2 i Papier 2", "Zwischen Nocny 2 und Papier 2 wechseln"),
                new("Switch between Nocny 2 dark and Papier 2 light themes", "Przełącz między ciemnym Nocny 2 a jasnym Papier 2", "Zwischen dunklem Nocny 2 und hellem Papier 2 wechseln")),
            new("action.lockNow",
                new("Lock", "Zablokuj", "Sperren"),
                new("Lock Brulion now", "Zablokuj Brulion teraz", "Brulion jetzt sperren"),
                new("Engage App Lock and clear visible note content", "Włącz blokadę aplikacji i ukryj widoczną treść notatek", "App-Sperre aktivieren und sichtbare Notizen ausblenden")),
            new("action.localePicker",
                new("Interface language", "Język interfejsu", "Oberflächensprache"),
                new("Interface language", "Język interfejsu", "Oberflächensprache"),
                new("Switch interface language between English, Polski, and Deutsch", "Zmień język interfejsu między English, Polski i Deutsch", "Sprache zwischen English, Polski und Deutsch wechseln")),
            new("settings.sectionList",
                new("Settings sections", "Sekcje ustawień", "Einstellungsbereiche"),
                new("Settings sections list", "Lista sekcji ustawień", "Liste der Einstellungsbereiche"),
                new("Choose one of the 20 settings categories", "Wybierz jedną z 20 kategorii ustawień", "Eine der 20 Einstellungskategorien wählen")),
            new("settings.closeToTrayToggle",
                new("Close to system tray", "Minimalizuj do zasobnika", "In den Infobereich schließen"),
                new("Close to system tray", "Minimalizuj do zasobnika systemowego", "In den System-Infobereich schließen"),
                new("Keep Brulion running in the Windows system tray when closing the main window", "Pozostaw Brulion w zasobniku systemu Windows po zamknięciu okna", "Brulion beim Schließen im Windows-Infobereich behalten")),
            new("banner.cryptoTcb",
                new("Hybrid Rust crypto TCB", "Hybrydowy moduł kryptografii Rust", "Hybrides Rust-Krypto-TCB"),
                new("Hybrid Rust crypto TCB status", "Stan hybrydowego modułu kryptografii Rust", "Status des hybriden Rust-Krypto-TCB"),
                new("Reports whether audited Rust E2EE and App Lock FFI is attached", "Informuje, czy podłączono zweryfikowany moduł Rust E2EE i blokady", "Zeigt an, ob das geprüfte Rust-E2EE-FFI verbunden ist")),
            new("banner.failClosed",
                new("Fail-closed host boundary", "Bezpieczna granica środowiska hosta", "Fail-Closed-Hostgrenze"),
                new("Fail-closed host runtime notice", "Powiadomienie o granicy środowiska hosta", "Hinweis zur Fail-Closed-Hostgrenze"),
                new("Reports operations requiring an attached audited host runtime", "Informuje o operacjach wymagających podłączonego środowiska hosta", "Meldet Vorgänge, die eine geprüfte Host-Laufzeit erfordern")),
            new("banner.statusAnnouncement",
                new("Status", "Stan", "Status"),
                new("Workspace status announcement", "Komunikat o stanie obszaru roboczego", "Statusmeldung des Arbeitsbereichs"),
                new("Announces saves, language changes, and unsaved-work actions", "Ogłasza zapisy, zmiany języka i ochronę niezapisanej pracy", "Meldet Speicherungen, Sprachwechsel und ungesicherte Änderungen")),
            new("overlay.appLock",
                new("Brulion is locked", "Brulion jest zablokowany", "Brulion ist gesperrt"),
                new("Brulion app lock cover", "Ekran blokady aplikacji Brulion", "Brulion App-Sperrbildschirm"),
                new("Hides notebook content until unlocked with your PIN or passphrase", "Ukrywa treść notatnika do czasu odblokowania PIN-em lub hasłem", "Verbirgt Notizbuchinhalte bis zur Entsperrung mit PIN oder Passwort")),
            new("banner.appLock",
                new("Brulion is locked", "Brulion jest zablokowany", "Brulion ist gesperrt"),
                new("App lock status announcement", "Komunikat stanu blokady aplikacji", "Statusmeldung der App-Sperre"),
                new("Announces lock and unlock transitions without echoing secrets", "Ogłasza zmiany blokady bez ujawniania PIN-u ani hasła", "Meldet Sperr- und Entsperrstatus ohne Geheimnisse anzuzeigen")),
            new("lock.pinInput",
                new("PIN or passphrase", "PIN lub hasło", "PIN oder Passwort"),
                new("App lock PIN or passphrase", "PIN lub hasło blokady aplikacji", "App-Sperre PIN oder Passwort"),
                new("Enter your PIN or passphrase and press Enter to unlock Brulion", "Wpisz PIN lub hasło i naciśnij Enter, aby odblokować Brulion", "PIN oder Passwort eingeben und Eingabe drücken zum Entsperren")),
            new("lock.unlockButton",
                new("Unlock", "Odblokuj", "Entsperren"),
                new("Unlock Brulion", "Odblokuj Brulion", "Brulion entsperren"),
                new("Unlock the workspace with the entered PIN or passphrase", "Odblokuj obszar roboczy podanym PIN-em lub hasłem", "Arbeitsbereich mit eingegebener PIN oder Passwort entsperren")),
            new("lock.errorStatus",
                new("App lock status", "Stan blokady aplikacji", "App-Sperrstatus"),
                new("App lock error message", "Komunikat błędu blokady aplikacji", "Fehlermeldung der App-Sperre"),
                new("Announces invalid PIN attempts without repeating entered text", "Ogłasza błędny PIN bez powtarzania wpisanego tekstu", "Meldet ungültige PIN-Versuche ohne Eingabetext zu wiederholen")),
            new("status.destination",
                new("Active destination", "Aktywny widok", "Aktive Ansicht"),
                new("Active destination", "Aktywny widok", "Aktive Ansicht"),
                new("Current active Brulion view", "Bieżący aktywny widok Bruliona", "Aktuell geöffnete Brulion-Ansicht")),
            new("status.message",
                new("Status message", "Komunikat stanu", "Statusmeldung"),
                new("Status message", "Komunikat stanu", "Statusmeldung"),
                new("Latest workspace status update", "Ostatnia aktualizacja stanu obszaru roboczego", "Letzte Statusmeldung des Arbeitsbereichs")),
        ];

        var map = new Dictionary<string, BrulionLocalizedControlCopy>(entries.Length, StringComparer.Ordinal);
        foreach (BrulionLocalizedControlCopy entry in entries)
        {
            map[entry.AutomationId] = entry;
        }
        return map;
    }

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
