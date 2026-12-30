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
            // Wave 1: Interactive Block Outliner & Inline Markdown
            new("editor.modeToggle",
                new("Outliner / Source", "Konspekt / Źródło", "Gliederung / Quelle"),
                new("Toggle outliner and raw Markdown source mode", "Przełącz między konspektem a kodem źródłowym Markdown", "Zwischen Gliederungs- und Markdown-Quellmodus wechseln"),
                new("Switch between the interactive block outliner and raw Markdown source editor without losing edits", "Przełącz między interaktywnym konspektem blokowym a edytorem źródłowym bez utraty zmian", "Zwischen interaktiver Blockgliederung und Quellcode-Editor wechseln, ohne Änderungen zu verlieren")),
            new("outliner.list",
                new("Outline blocks", "Bloki konspektu", "Gliederungsblöcke"),
                new("Interactive Markdown block outliner", "Interaktywny konspekt blokowy Markdown", "Interaktive Markdown-Blockgliederung"),
                new("Structured Markdown blocks supporting folding, tasks, indenting, reordering, and inline links", "Strukturalne bloki Markdown ze zwijaniem, zadaniami, wcięciami, zmianą kolejności i linkami", "Strukturierte Markdown-Blöcke mit Einklappen, Aufgaben, Einrückung, Sortierung und Links")),
            new("outliner.blockEditInput",
                new("Edit selected block…", "Edytuj zaznaczony blok…", "Ausgewählten Block bearbeiten…"),
                new("Selected block text editor", "Pole edycji zaznaczonego bloku", "Textfeld des ausgewählten Blocks"),
                new("Modify text of the selected block and apply changes", "Zmodyfikuj tekst zaznaczonego bloku i zatwierdź zmiany", "Text des ausgewählten Blocks ändern und übernehmen")),
            new("outliner.applyEditButton",
                new("Apply", "Zastosuj", "Übernehmen"),
                new("Apply edit to selected block", "Zastosuj zmiany do zaznaczonego bloku", "Änderungen auf den Block anwenden"),
                new("Update the selected block text in the active Markdown buffer", "Zaktualizuj treść zaznaczonego bloku w aktywnym buforze Markdown", "Blocktext im aktiven Markdown-Puffer aktualisieren")),
            new("outliner.indentButton",
                new("Indent", "Wcięcie", "Einrücken"),
                new("Indent selected block", "Zwiększ wcięcie zaznaczonego bloku", "Ausgewählten Block einrücken"),
                new("Increase indentation level of the selected block", "Zwiększ poziom wcięcia zaznaczonego bloku", "Einrückungsebene des ausgewählten Blocks erhöhen")),
            new("outliner.outdentButton",
                new("Outdent", "Cofnij wcięcie", "Ausrücken"),
                new("Outdent selected block", "Zmniejsz wcięcie zaznaczonego bloku", "Ausgewählten Block ausrücken"),
                new("Decrease indentation level of the selected block", "Zmniejsz poziom wcięcia zaznaczonego bloku", "Einrückungsebene des ausgewählten Blocks verringern")),
            new("outliner.moveUpButton",
                new("Move up", "W górę", "Nach oben"),
                new("Move selected block up", "Przenieś zaznaczony blok w górę", "Ausgewählten Block nach oben verschieben"),
                new("Swap the selected block with the previous block", "Zamień zaznaczony blok z poprzednim blokiem", "Ausgewählten Block mit dem vorherigen tauschen")),
            new("outliner.moveDownButton",
                new("Move down", "W dół", "Nach unten"),
                new("Move selected block down", "Przenieś zaznaczony blok w dół", "Ausgewählten Block nach unten verschieben"),
                new("Swap the selected block with the next block", "Zamień zaznaczony blok z następnym blokiem", "Ausgewählten Block mit dem nächsten tauschen")),
            new("outliner.foldButton",
                new("Fold / Unfold", "Zwiń / Rozwiń", "Einklappen / Ausklappen"),
                new("Toggle fold state of selected block", "Przełącz zwinięcie zaznaczonego bloku", "Einklappstatus des ausgewählten Blocks umschalten"),
                new("Collapse or expand nested child blocks or multiline blocks", "Zwiń lub rozwiń zagnieżdżone bloki potomne albo bloki wielowierszowe", "Untergeordnete oder mehrzeilige Blöcke ein- oder ausklappen")),
            new("outliner.insertButton",
                new("Add block", "Dodaj blok", "Block hinzufügen"),
                new("Insert new bullet block after selection", "Wstaw nowy blok listy po zaznaczeniu", "Neuen Aufzählungsblock nach der Auswahl einfügen"),
                new("Insert a new bullet block immediately below the selected block", "Wstaw nowy blok listy bezpośrednio pod zaznaczonym blokiem", "Neuen Block direkt unter dem ausgewählten einfügen")),
            new("outliner.deleteButton",
                new("Delete block", "Usuń blok", "Block löschen"),
                new("Delete selected block", "Usuń zaznaczony blok", "Ausgewählten Block löschen"),
                new("Remove the selected block from the active note buffer", "Usuń zaznaczony blok z aktywnego bufora notatki", "Ausgewählten Block aus der aktiven Notiz entfernen")),
            new("outliner.linksList",
                new("Links & tags", "Linki i tagi", "Links & Schlagwörter"),
                new("Clickable wikilinks and tags in active note", "Klikalne linki wiki i tagi w aktywnej notatce", "Anklickbare Wikilinks und Schlagwörter der aktiven Notiz"),
                new("Select a wikilink to open its note or a tag to search matching notes", "Wybierz link wiki, aby otworzyć notatkę, lub tag, aby wyszukać pasujące strony", "Wikilink wählen, um die Notiz zu öffnen, oder Schlagwort suchen")),
            // Wave 1: Editable Bases Table
            new("bases.filterInput",
                new("Filter rows…", "Filtruj wiersze…", "Zeilen filtern…"),
                new("Filter base table rows", "Filtruj wiersze tabeli bazy", "Tabellenzeilen der Datenbank filtern"),
                new("Filter visible rows by title, path, or any cell value", "Filtruj widoczne wiersze według tytułu, ścieżki lub wartości komórki", "Sichtbare Zeilen nach Titel, Pfad oder Zellwert filtern")),
            new("bases.sortColumnPicker",
                new("Sort column", "Kolumna sortowania", "Sortierspalte"),
                new("Sort base table by column", "Sortuj tabelę bazy według kolumny", "Datenbanktabelle nach Spalte sortieren"),
                new("Choose a column used to sort table rows", "Wybierz kolumnę do sortowania wierszy tabeli", "Spalte zum Sortieren der Zeilen wählen")),
            new("bases.sortDirButton",
                new("Asc / Desc", "Rosnąco / Malejąco", "Aufst. / Abst."),
                new("Toggle base table sort direction", "Przełącz kierunek sortowania tabeli bazy", "Sortierrichtung der Tabelle umschalten"),
                new("Switch between ascending and descending row order", "Przełącz między sortowaniem rosnącym a malejącym", "Zwischen aufsteigender und absteigender Sortierung wechseln")),
            new("bases.newRowInput",
                new("New row title…", "Tytuł nowego wiersza…", "Neuer Zeilentitel…"),
                new("New base row title", "Tytuł nowego wiersza bazy", "Titel der neuen Datenbankzeile"),
                new("Enter a title for a new row and click Add row", "Wpisz tytuł nowego wiersza i kliknij Dodaj wiersz", "Titel eingeben und Zeile hinzufügen klicken")),
            new("bases.addRowButton",
                new("Add row", "Dodaj wiersz", "Zeile hinzufügen"),
                new("Add row to base table", "Dodaj wiersz do tabeli bazy", "Zeile zur Datenbanktabelle hinzufügen"),
                new("Append a new editable row to the active base table", "Dodaj nowy edytowalny wiersz do aktywnej tabeli bazy", "Neue bearbeitbare Zeile zur Tabelle hinzufügen")),
            new("bases.cellColumnPicker",
                new("Column", "Kolumna", "Spalte"),
                new("Select base column to edit", "Wybierz kolumnę bazy do edycji", "Datenbankspalte zum Bearbeiten wählen"),
                new("Choose which property column to update for the selected row", "Wybierz kolumnę właściwości do edycji w zaznaczonym wierszu", "Eigenschaftsspalte der ausgewählten Zeile wählen")),
            new("bases.cellValueInput",
                new("Cell value…", "Wartość komórki…", "Zellenwert…"),
                new("Selected base cell value", "Wartość zaznaczonej komórki bazy", "Wert der ausgewählten Zelle"),
                new("Edit the value for the selected row and column", "Edytuj wartość dla zaznaczonego wiersza i kolumny", "Wert für ausgewählte Zeile und Spalte bearbeiten")),
            new("bases.applyCellButton",
                new("Update cell", "Zaktualizuj komórkę", "Zelle aktualisieren"),
                new("Apply edit to selected base cell", "Zastosuj zmianę do zaznaczonej komórki bazy", "Zellenänderung übernehmen"),
                new("Save the edited value into the selected row cell", "Zapisz zmienioną wartość w zaznaczonej komórce wiersza", "Geänderten Wert in die ausgewählte Zelle übernehmen")),
            new("bases.deleteRowButton",
                new("Delete row", "Usuń wiersz", "Zeile löschen"),
                new("Delete selected base row", "Usuń zaznaczony wiersz bazy", "Ausgewählte Zeile löschen"),
                new("Remove the selected row from the pending table changes", "Usuń zaznaczony wiersz z bieżących zmian tabeli", "Ausgewählte Zeile aus den Tabellenänderungen entfernen")),
            new("bases.saveButton",
                new("Save base", "Zapisz bazę", "Datenbank speichern"),
                new("Save base table changes", "Zapisz zmiany w tabeli bazy", "Änderungen der Datenbanktabelle speichern"),
                new("Save base definition via bases.save and modified cells via bases.saveCells", "Zapisz definicję bazy przez bases.save oraz zmienione komórki przez bases.saveCells", "Definition über bases.save und geänderte Zellen über bases.saveCells speichern")),
            new("bases.errorBanner",
                new("Base save status", "Stan zapisu bazy", "Datenbank-Speicherstatus"),
                new("Base table error or conflict notice", "Komunikat błędu lub konfliktu bazy", "Fehler- oder Konflikthinweis der Datenbank"),
                new("Reports backend errors or formula-column edit refusals honestly", "Uczciwie informuje o błędach zapisu lub blokadzie edycji kolumn formuł", "Meldet Backend-Fehler oder schreibgeschützte Formelspalten")),
            // Wave 1: Host-wired PDF Page Rendering
            new("pdf.prevPageButton",
                new("Previous", "Poprzednia", "Zurück"),
                new("Previous PDF page", "Poprzednia strona PDF", "Vorherige PDF-Seite"),
                new("Go to the previous PDF page and render it", "Przejdź do poprzedniej strony PDF i ją wyrenderuj", "Zur vorherigen PDF-Seite wechseln und rendern")),
            new("pdf.nextPageButton",
                new("Next", "Następna", "Weiter"),
                new("Next PDF page", "Następna strona PDF", "Nächste PDF-Seite"),
                new("Go to the next PDF page and render it", "Przejdź do następnej strony PDF i ją wyrenderuj", "Zur nächsten PDF-Seite wechseln und rendern")),
            new("pdf.zoomOutButton",
                new("Zoom −", "Pomniejsz", "Verkleinern"),
                new("Zoom out PDF page", "Pomniejsz stronę PDF", "PDF-Seite verkleinern"),
                new("Decrease PDF render DPI", "Zmniejsz rozdzielczość DPI renderowania PDF", "Render-DPI für PDF verringern")),
            new("pdf.zoomInButton",
                new("Zoom +", "Powiększ", "Vergrößern"),
                new("Zoom in PDF page", "Powiększ stronę PDF", "PDF-Seite vergrößern"),
                new("Increase PDF render DPI", "Zwiększ rozdzielczość DPI renderowania PDF", "Render-DPI für PDF erhöhen")),
            new("pdf.renderButton",
                new("Render page", "Renderuj stronę", "Seite rendern"),
                new("Render current PDF page via host effect", "Wyrenderuj bieżącą stronę PDF przez efekt hosta", "Aktuelle PDF-Seite über Host-Effekt rendern"),
                new("Invoke host PDF renderer for the current page and zoom level", "Uruchom renderer PDF hosta dla bieżącej strony i powiększenia", "Host-PDF-Renderer für die aktuelle Seite und Zoomstufe aufrufen")),
            new("pdf.renderStatus",
                new("PDF render status", "Stan renderowania PDF", "PDF-Renderstatus"),
                new("PDF render status announcement", "Komunikat o stanie renderowania PDF", "Statusmeldung des PDF-Renderers"),
                new("Reports rendered page dimensions or honest fail-closed renderer errors", "Informuje o wymiarach wyrenderowanej strony lub uczciwie zgłasza brak renderera PDF", "Meldet Seitenabmessungen oder ehrliche Fail-Closed-Rendererfehler")),
            new("pdf.renderSurface",
                new("Rendered PDF page", "Wyrenderowana strona PDF", "Gerenderte PDF-Seite"),
                new("Rendered PDF page image surface", "Powierzchnia obrazu wyrenderowanej strony PDF", "Bildfläche der gerenderten PDF-Seite"),
                new("Displays the PNG page rendered by the attached host PDF runtime", "Wyświetla stronę PNG wyrenderowaną przez podłączony silnik PDF hosta", "Zeigt die vom Host-PDF-Renderer erzeugte PNG-Seite")),
            // Wave 2: Interactive Canvas & Graph
            new("canvas.zoomOutButton",
                new("Zoom −", "Pomniejsz", "Verkleinern"),
                new("Zoom out canvas board", "Pomniejsz tablicę Canvas", "Canvas-Board verkleinern"),
                new("Decrease canvas zoom level (min 25%)", "Zmniejsz powiększenie tablicy Canvas (min. 25%)", "Canvas-Zoomstufe verringern (min. 25 %)")),
            new("canvas.zoomInButton",
                new("Zoom +", "Powiększ", "Vergrößern"),
                new("Zoom in canvas board", "Powiększ tablicę Canvas", "Canvas-Board vergrößern"),
                new("Increase canvas zoom level (max 400%)", "Zwiększ powiększenie tablicy Canvas (maks. 400%)", "Canvas-Zoomstufe erhöhen (max. 400 %)")),
            new("canvas.resetViewportButton",
                new("Reset view", "Resetuj widok", "Ansicht zurücksetzen"),
                new("Reset canvas pan and zoom", "Zresetuj przesunięcie i powiększenie Canvas", "Canvas-Verschiebung und Zoom zurücksetzen"),
                new("Center canvas viewport back at 100% zoom", "Przywróć widok tablicy Canvas do 100% i pozycji początkowej", "Canvas-Ansicht auf 100 % und Ursprung zurücksetzen")),
            new("canvas.panLeftButton",
                new("←", "←", "←"),
                new("Pan canvas left", "Przesuń Canvas w lewo", "Canvas nach links verschieben"),
                new("Pan the canvas viewport left", "Przesuń widok tablicy Canvas w lewo", "Den Canvas-Ausschnitt nach links verschieben")),
            new("canvas.panRightButton",
                new("→", "→", "→"),
                new("Pan canvas right", "Przesuń Canvas w prawo", "Canvas nach rechts verschieben"),
                new("Pan the canvas viewport right", "Przesuń widok tablicy Canvas w prawo", "Den Canvas-Ausschnitt nach rechts verschieben")),
            new("canvas.panUpButton",
                new("↑", "↑", "↑"),
                new("Pan canvas up", "Przesuń Canvas w górę", "Canvas nach oben verschieben"),
                new("Pan the canvas viewport up", "Przesuń widok tablicy Canvas w górę", "Den Canvas-Ausschnitt nach oben verschieben")),
            new("canvas.panDownButton",
                new("↓", "↓", "↓"),
                new("Pan canvas down", "Przesuń Canvas w dół", "Canvas nach unten verschieben"),
                new("Pan the canvas viewport down", "Przesuń widok tablicy Canvas w dół", "Den Canvas-Ausschnitt nach unten verschieben")),
            new("canvas.addNodeInput",
                new("Node text or note path…", "Tekst węzła lub ścieżka notatki…", "Knotentext oder Notizpfad…"),
                new("New canvas node label", "Etykieta nowego węzła Canvas", "Beschriftung des neuen Canvas-Knotens"),
                new("Enter text for a new card or a relative note path", "Wpisz treść nowej karty lub ścieżkę względną notatki", "Text für eine neue Karte oder relativen Notizpfad eingeben")),
            new("canvas.addNodeButton",
                new("Add node", "Dodaj węzeł", "Knoten hinzufügen"),
                new("Add node to active canvas", "Dodaj węzeł do aktywnej tablicy Canvas", "Knoten zum aktiven Canvas hinzufügen"),
                new("Insert a new text node on the active canvas board", "Wstaw nowy węzeł tekstowy na aktywnej tablicy Canvas", "Einen neuen Textknoten auf dem aktiven Canvas einfügen")),
            new("canvas.moveSelectedButton",
                new("Nudge +24", "Przesuń +24", "Verschieben +24"),
                new("Move selected canvas node", "Przesuń zaznaczony węzeł Canvas", "Ausgewählten Canvas-Knoten verschieben"),
                new("Move the selected node diagonally by 24 pixels and mark dirty", "Przesuń zaznaczony węzeł o 24 piksele i oznacz zmiany do zapisu", "Ausgewählten Knoten um 24 Pixel verschieben")),
            new("canvas.deleteSelectedButton",
                new("Delete node", "Usuń węzeł", "Knoten löschen"),
                new("Delete selected canvas node", "Usuń zaznaczony węzeł Canvas", "Ausgewählten Canvas-Knoten löschen"),
                new("Remove the selected node and any incident edges", "Usuń zaznaczony węzeł oraz powiązane krawędzie", "Ausgewählten Knoten und verbundene Kanten entfernen")),
            new("canvas.activateSelectedButton",
                new("Open link", "Otwórz link", "Link öffnen"),
                new("Activate selected canvas node", "Aktywuj zaznaczony węzeł Canvas", "Ausgewählten Canvas-Knoten öffnen"),
                new("Open the note linked by the selected file node inside the vault jail", "Otwórz notatkę wskazywaną przez zaznaczony węzeł pliku", "Die verknüpfte Notiz des ausgewählten Dateiknotens öffnen")),
            new("canvas.saveButton",
                new("Save canvas", "Zapisz Canvas", "Canvas speichern"),
                new("Save active canvas board", "Zapisz aktywną tablicę Canvas", "Aktives Canvas-Board speichern"),
                new("Persist nodes and edges via canvas.save", "Zapisz węzły i krawędzie przez canvas.save", "Knoten und Kanten über canvas.save speichern")),
            new("canvas.errorBanner",
                new("Canvas status", "Stan Canvas", "Canvas-Status"),
                new("Canvas error or save status", "Komunikat błędu lub zapisu tablicy Canvas", "Fehler- oder Speicherstatus des Canvas"),
                new("Displays honest canvas save errors or disallowed link blocks", "Uczciwie pokazuje błędy zapisu tablicy Canvas lub zablokowane linki", "Zeigt ehrliche Speicherfehler oder blockierte unsichere Links")),
            new("canvas.surface",
                new("Canvas surface", "Powierzchnia Canvas", "Canvas-Fläche"),
                new("Interactive canvas drawing surface", "Interaktywna powierzchnia tablicy Canvas", "Interaktive Canvas-Zeichenfläche"),
                new("Click to select a node, double-click to open linked note, scroll or buttons to zoom", "Kliknij, aby zaznaczyć węzeł, kliknij dwukrotnie, aby otworzyć notatkę", "Klicken zum Auswählen, Doppelklick zum Öffnen der verknüpften Notiz")),
            new("canvas.zoomLabel",
                new("100%", "100%", "100%"),
                new("Canvas zoom percentage", "Poziom powiększenia tablicy Canvas", "Canvas-Zoomstufe"),
                new("Current canvas zoom percentage", "Bieżący procent powiększenia tablicy Canvas", "Aktuelle Zoomstufe des Canvas")),
            new("graph.zoomOutButton",
                new("Zoom −", "Pomniejsz", "Verkleinern"),
                new("Zoom out knowledge graph", "Pomniejsz graf wiedzy", "Wissensgraf verkleinern"),
                new("Decrease graph zoom level (min 25%)", "Zmniejsz powiększenie grafu (min. 25%)", "Graf-Zoomstufe verringern (min. 25 %)")),
            new("graph.zoomInButton",
                new("Zoom +", "Powiększ", "Vergrößern"),
                new("Zoom in knowledge graph", "Powiększ graf wiedzy", "Wissensgraf vergrößern"),
                new("Increase graph zoom level (max 400%)", "Zwiększ powiększenie grafu (maks. 400%)", "Graf-Zoomstufe erhöhen (max. 400 %)")),
            new("graph.resetViewportButton",
                new("Reset view", "Resetuj widok", "Ansicht zurücksetzen"),
                new("Reset graph pan and zoom", "Zresetuj przesunięcie i powiększenie grafu", "Graf-Verschiebung und Zoom zurücksetzen"),
                new("Center knowledge graph back at 100% zoom", "Przywróć graf do 100% i pozycji początkowej", "Graf auf 100 % und Ursprung zurücksetzen")),
            new("graph.activateNodeButton",
                new("Open node", "Otwórz węzeł", "Knoten öffnen"),
                new("Open selected graph note node", "Otwórz notatkę wybranego węzła grafu", "Ausgewählte Graf-Notiz öffnen"),
                new("Navigate to the note represented by the selected graph node", "Przejdź do notatki reprezentowanej przez zaznaczony węzeł grafu", "Zur Notiz des ausgewählten Graf-Knotens wechseln")),
            new("graph.surface",
                new("Graph surface", "Powierzchnia grafu", "Graf-Fläche"),
                new("Interactive knowledge graph surface", "Interaktywna powierzchnia grafu wiedzy", "Interaktive Fläche des Wissensgrafen"),
                new("Click a node to select it, double-click to open the note", "Kliknij węzeł, aby go zaznaczyć, kliknij dwukrotnie, aby otworzyć notatkę", "Knoten anklicken zum Auswählen, Doppelklick zum Öffnen")),
            new("graph.zoomLabel",
                new("100%", "100%", "100%"),
                new("Graph zoom percentage", "Poziom powiększenia grafu", "Graf-Zoomstufe"),
                new("Current graph zoom percentage", "Bieżący procent powiększenia grafu", "Aktuelle Zoomstufe des Grafen")),
            // Wave 2: Declarative Extension ViewTree Renderer
            new("extension.renderViewButton",
                new("Render view", "Renderuj widok", "Ansicht rendern"),
                new("Render extension declarative ViewTree", "Wyrenderuj deklaratywny widok rozszerzenia", "Deklarative Erweiterungsansicht rendern"),
                new("Load the selected extension's declarative view via extensions.sandboxRenderView", "Wczytaj deklaratywny widok rozszerzenia przez extensions.sandboxRenderView", "Deklarative Erweiterungsansicht über extensions.sandboxRenderView laden")),
            new("extension.viewActionInput",
                new("Command ID (e.g. nawyki.summary)…", "ID polecenia (np. nawyki.summary)…", "Befehls-ID (z. B. nawyki.summary)…"),
                new("Extension action command ID", "Identyfikator polecenia rozszerzenia", "Befehls-ID der Erweiterung"),
                new("Enter the command ID to run via extensions.runCommand", "Wpisz ID polecenia do uruchomienia przez extensions.runCommand", "Befehls-ID für extensions.runCommand eingeben")),
            new("extension.viewActionButton",
                new("Run command", "Uruchom polecenie", "Befehl ausführen"),
                new("Invoke extension command action", "Uruchom polecenie rozszerzenia", "Erweiterungsbefehl ausführen"),
                new("Dispatch extensions.runCommand and report honest sandbox errors", "Wywołaj extensions.runCommand i uczciwie zgłaszaj błędy piaskownicy", "extensions.runCommand aufrufen und Sandbox-Fehler ehrlich melden")),
            new("extension.viewErrorBanner",
                new("Extension view status", "Stan widoku rozszerzenia", "Status der Erweiterungsansicht"),
                new("Extension ViewTree error or status notice", "Komunikat błędu lub stanu widoku rozszerzenia", "Fehler- oder Statushinweis der Erweiterungsansicht"),
                new("Surfaces sandbox boundary errors, disallowed link blocks, or depth-limit failures", "Zgłasza błędy piaskownicy, zablokowane linki lub przekroczenie limitu głębokości", "Meldet Sandbox-Fehler, blockierte Links oder Tiefenlimits")),
            new("extension.viewSurface",
                new("Extension view", "Widok rozszerzenia", "Erweiterungsansicht"),
                new("Rendered declarative extension ViewTree", "Wyrenderowane drzewo widoku rozszerzenia", "Gerenderte deklarative Erweiterungsansicht"),
                new("Interactive controls rendered from typed extension ViewTree nodes", "Interaktywne kontrolki wyrenderowane z typowanych węzłów ViewTree", "Interaktive Steuerelemente aus typisierten ViewTree-Knoten")),
            // Wave 2: Code Mode Git-Diff & PTY Panel
            new("projects.diffFilePicker",
                new("Changed file", "Zmieniony plik", "Geänderte Datei"),
                new("Select file in git diff viewer", "Wybierz plik w przeglądarce diff Git", "Datei im Git-Diff-Viewer auswählen"),
                new("Switch between modified files parsed from unified git diff output", "Przełączaj się między zmienionymi plikami z ujednoliconego diffu Git", "Zwischen geänderten Dateien im Unified-Diff wechseln")),
            new("projects.diffList",
                new("Git diff lines", "Linie diff Git", "Git-Diff-Zeilen"),
                new("Structured unified git diff lines", "Ustrukturyzowane linie ujednoliconego diffu Git", "Strukturierte Zeilen des Git-Diffs"),
                new("Displays hunks, added, removed, and context lines with line numbers", "Pokazuje sekcje oraz dodane, usunięte i kontekstowe linie z numerami", "Zeigt Hunks sowie hinzugefügte, entfernte und Kontextzeilen")),
            new("projects.diffErrorBanner",
                new("Diff status", "Stan diff", "Diff-Status"),
                new("Git diff viewer status or error message", "Stan lub błąd przeglądarki diff Git", "Status- oder Fehlermeldung des Git-Diff-Viewers"),
                new("Reports empty diff state or parsing issues honestly", "Uczciwie informuje o pustym diffie lub błędach parsowania", "Meldet leeren Diff oder Parse-Fehler ehrlich")),
            new("projects.ptyOpenButton",
                new("Open PTY", "Otwórz PTY", "PTY öffnen"),
                new("Open host-wired PTY terminal session", "Otwórz sesję terminala PTY hosta", "Host-verbundene PTY-Sitzung öffnen"),
                new("Request a PTY terminal session via brulion_session_host_effect (host_pty_required)", "Zażądaj sesji terminala PTY przez brulion_session_host_effect (host_pty_required)", "PTY-Sitzung über brulion_session_host_effect (host_pty_required) anfordern")),
            new("projects.ptyReadButton",
                new("Read PTY", "Odczytaj PTY", "PTY lesen"),
                new("Read output from active PTY terminal session", "Odczytaj wyjście z aktywnej sesji PTY", "Ausgabe der aktiven PTY-Sitzung lesen"),
                new("Poll live terminal output from the attached host PTY runtime", "Pobierz bieżące wyjście terminala z podłączonego środowiska PTY hosta", "Aktuelle Terminalausgabe von der verbundenen Host-PTY-Laufzeit abrufen")),
            new("projects.ptyResizeButton",
                new("Resize 120×36", "Zmień rozmiar 120×36", "Größe 120×36"),
                new("Resize active PTY terminal session", "Zmień rozmiar aktywnej sesji PTY", "Größe der aktiven PTY-Sitzung ändern"),
                new("Send a PTY resize effect to the attached host runtime", "Wyślij żądanie zmiany rozmiaru PTY do środowiska hosta", "PTY-Größenänderung an die Hostlaufzeit senden")),
            new("projects.ptyCloseButton",
                new("Close PTY", "Zamknij PTY", "PTY schließen"),
                new("Close active PTY terminal session", "Zamknij aktywną sesję PTY", "Aktive PTY-Sitzung schließen"),
                new("Terminate the host-wired PTY session and clear session state", "Zakończ sesję PTY hosta i wyczyść jej stan", "Host-verbundene PTY-Sitzung beenden und Status leeren")),
            new("projects.ptyInput",
                new("Terminal command…", "Polecenie terminala…", "Terminalbefehl…"),
                new("PTY terminal command input", "Pole polecenia terminala PTY", "Eingabefeld für PTY-Befehle"),
                new("Enter input to transmit to the open PTY session", "Wpisz dane do wysłania do otwartej sesji PTY", "Eingabe für die offene PTY-Sitzung eingeben")),
            new("projects.ptySendButton",
                new("Send", "Wyślij", "Senden"),
                new("Send input to PTY session", "Wyślij dane do sesji PTY", "Eingabe an PTY-Sitzung senden"),
                new("Transmit command text to the host PTY runtime", "Prześlij tekst polecenia do środowiska PTY hosta", "Befehlstext an die Host-PTY-Laufzeit senden")),
            new("projects.ptyOutputList",
                new("PTY output", "Wyjście PTY", "PTY-Ausgabe"),
                new("Terminal PTY output buffer", "Bufor wyjścia terminala PTY", "Ausgabepuffer des PTY-Terminals"),
                new("Monospace log of PTY stdout/stderr scrubbed automatically on App Lock", "Log wyjścia terminala PTY czyszczony automatycznie przy blokadzie aplikacji", "Ausgabepuffer, der bei App-Sperre automatisch geleert wird")),
            new("projects.ptyStatusBanner",
                new("PTY status", "Stan PTY", "PTY-Status"),
                new("Host PTY runtime status notice", "Komunikat o stanie środowiska PTY hosta", "Statushinweis der Host-PTY-Laufzeit"),
                new("Fails closed honestly when host PTY runtime is not attached", "Uczciwie zgłasza brak środowiska PTY hosta (fail-closed)", "Meldet fehlende Host-PTY-Laufzeit ehrlich (Fail-Closed)")),
            // Wave 2: Excalidraw-compatible DrawingBoard dialog controls
            new("aux.drawing.toolPicker",
                new("Tool", "Narzędzie", "Werkzeug"),
                new("Drawing board active tool selector", "Wybór aktywnego narzędzia tablicy rysunkowej", "Aktives Zeichenwerkzeug auswählen"),
                new("Choose select, pen, rectangle, ellipse, arrow, or text tool", "Wybierz narzędzie: zaznacz, pióro, prostokąt, elipsa, strzałka lub tekst", "Auswahl-, Stift-, Rechteck-, Ellipsen-, Pfeil- oder Textwerkzeug wählen")),
            new("aux.drawing.textInput",
                new("Label text…", "Tekst etykiety…", "Beschriftung…"),
                new("Drawing board text label input", "Pole tekstu etykiety na tablicy rysunkowej", "Textfeld für Beschriftung auf dem Zeichenbrett"),
                new("Text inserted when using the Text tool", "Tekst wstawiany przy użyciu narzędzia Tekst", "Text, der mit dem Textwerkzeug eingefügt wird")),
            new("aux.drawing.undoButton",
                new("Undo", "Cofnij", "Rückgängig"),
                new("Undo last drawing action", "Cofnij ostatnią operację rysowania", "Letzte Zeichenaktion rückgängig machen"),
                new("Revert the most recent drawing edit", "Cofnij ostatnią zmianę na tablicy rysunkowej", "Letzte Änderung auf dem Zeichenbrett rückgängig machen")),
            new("aux.drawing.redoButton",
                new("Redo", "Ponów", "Wiederholen"),
                new("Redo last undone drawing action", "Ponów ostatnią cofniętą operację rysowania", "Rückgängig gemachte Zeichenaktion wiederholen"),
                new("Reapply the most recently undone drawing edit", "Przywróć ostatnio cofniętą zmianę na tablicy rysunkowej", "Rückgängig gemachte Änderung wiederherstellen")),
            new("aux.drawing.deleteButton",
                new("Delete", "Usuń", "Löschen"),
                new("Delete selected drawing element", "Usuń zaznaczony element rysunku", "Ausgewähltes Zeichenelement löschen"),
                new("Remove the currently selected shape or stroke", "Usuń aktualnie zaznaczony kształt lub kreskę", "Ausgewählte Form oder Linie entfernen")),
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
