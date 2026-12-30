using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.Json;
using System.Xml.Linq;
using Brulion.WinUI;

static void Require(bool condition, string message)
{
    if (!condition)
    {
        throw new InvalidOperationException($"FAIL: {message}");
    }
}

static bool IsExpectedDestinationResponse(BrulionDestinationKind kind, BrulionRpcResponse resp) => kind switch
{
    BrulionDestinationKind.WebViewer => resp.RequiresHostTls,
    _ => resp.IsOk,
};

// 1. Static C-ABI contract checks (ABI version, crate version, Nocny 2 & Papier 2 tokens)
uint abi = BrulionNative.AbiVersion();
Require(abi == 1u, $"Expected ABI version 1, got {abi}");

string version = BrulionNative.Version();
Require(!string.IsNullOrWhiteSpace(version), "Version string must be non-empty");

string tokensJson = BrulionNative.DesignTokensJson();
Require(
    tokensJson.Contains(BrulionThemeTokens.Nocny2Bg, StringComparison.Ordinal)
        && tokensJson.Contains(BrulionThemeTokens.Nocny2Accent, StringComparison.Ordinal)
        && tokensJson.Contains(BrulionThemeTokens.Papier2Bg, StringComparison.Ordinal)
        && tokensJson.Contains(BrulionThemeTokens.Papier2Accent, StringComparison.Ordinal),
    "Design tokens JSON missing Nocny 2 / Papier 2 tokens");

// 2. Canonical registries parity check (21 destinations, 6 auxiliary views, 20 settings sections, 5 shortcuts)
string[] expectedDestIds =
[
    "journal", "calendar", "tasks", "flashcards", "habits", "gym", "canvas", "bases",
    "allPages", "tags", "graph", "search", "attachments", "agents", "projects",
    "extensions", "extension", "settings", "page", "pdf", "webViewer",
];
Require(
    BrulionRegistries.Destinations.Count == BrulionRegistries.ExpectedDestinationCount,
    $"Expected 21 destinations, got {BrulionRegistries.Destinations.Count}");
Require(
    expectedDestIds.All(id => BrulionRegistries.Destinations.Any(d => d.Id == id)),
    "Destination registry missing one or more canonical DestinationKind IDs");
Require(
    BrulionRegistries.Destinations.All(d => !string.IsNullOrWhiteSpace(d.AutomationId) && !string.IsNullOrWhiteSpace(d.AutomationName)),
    "Every destination must carry UIA AutomationId and AutomationName");
Require(
    BrulionThemeTokens.CanonicalDestinations.Count == 21,
    "BrulionThemeTokens.CanonicalDestinations must expose all 21 IDs");

string[] expectedAuxIds = ["StartView", "IntroView", "DrawingBoard", "ScanView", "BackupsView", "LogsView"];
Require(
    BrulionRegistries.AuxiliaryViews.Count == BrulionRegistries.ExpectedAuxiliaryCount,
    $"Expected 6 auxiliary views, got {BrulionRegistries.AuxiliaryViews.Count}");
Require(
    expectedAuxIds.All(id => BrulionRegistries.AuxiliaryViews.Any(a => a.Id == id)),
    "Auxiliary registry missing one or more required auxiliary view IDs");

string[] expectedSettingsIds =
[
    "appearance", "editor", "layout", "shortcuts", "language", "vault", "sync", "ai",
    "media", "security", "reminders", "backups", "system", "about", "integrations",
    "automation", "io", "publish", "extensions", "android",
];
Require(
    BrulionRegistries.SettingsSections.Count == BrulionRegistries.ExpectedSettingsSectionCount,
    $"Expected 20 settings sections, got {BrulionRegistries.SettingsSections.Count}");
Require(
    expectedSettingsIds.All(id => BrulionRegistries.SettingsSections.Any(s => s.Id == id)),
    "Settings registry missing one or more canonical SettingsSectionId values");
Require(
    BrulionRegistries.GetSettingsSection(BrulionSettingsSectionId.Android).IsAndroidOnly,
    "android settings section must be marked IsAndroidOnly on Windows");
Require(
    BrulionRegistries.SettingsSections.Count(s => s.IsAndroidOnly) == 1,
    "Only the android settings section should be marked IsAndroidOnly");
Require(
    BrulionRegistries.Shortcuts.Count == BrulionRegistries.ExpectedShortcutCount,
    $"Expected {BrulionRegistries.ExpectedShortcutCount} canonical keyboard accelerators (Ctrl+K, Ctrl+N, Ctrl+S, Ctrl+Shift+F, F11, Escape), got {BrulionRegistries.Shortcuts.Count}");
Require(
    BrulionRegistries.Shortcuts.Any(s => s.Accelerator == "Escape"),
    "Shortcuts registry must include Escape overlay dismissal");

// 2a. Localized EN / PL / DE UIA metadata parity across all 21 destinations, 6 aux dialogs, 20 settings sections, and controls
foreach (string loc in new[] { "en", "pl", "de" })
{
    foreach (BrulionDestinationDescriptor dest in BrulionRegistries.Destinations)
    {
        string title = BrulionRegistries.GetLocalizedDestinationTitle(dest.Kind, loc);
        string autoName = BrulionRegistries.GetLocalizedDestinationAutomationName(dest.Kind, loc);
        string help = BrulionRegistries.GetLocalizedDestinationHelpText(dest.Kind, loc);
        Require(!string.IsNullOrWhiteSpace(title) && !string.IsNullOrWhiteSpace(autoName) && !string.IsNullOrWhiteSpace(help),
            $"Missing localized destination UIA metadata for '{dest.Id}' ({loc})");
    }
    foreach (BrulionAuxiliaryDescriptor aux in BrulionRegistries.AuxiliaryViews)
    {
        string title = BrulionRegistries.GetLocalizedAuxiliaryTitle(aux.View, loc);
        string autoName = BrulionRegistries.GetLocalizedAuxiliaryAutomationName(aux.View, loc);
        string help = BrulionRegistries.GetLocalizedAuxiliaryHelpText(aux.View, loc);
        Require(!string.IsNullOrWhiteSpace(title) && !string.IsNullOrWhiteSpace(autoName) && !string.IsNullOrWhiteSpace(help),
            $"Missing localized auxiliary UIA metadata for '{aux.Id}' ({loc})");
    }
    foreach (BrulionSettingsSectionDescriptor sec in BrulionRegistries.SettingsSections)
    {
        string title = BrulionRegistries.GetLocalizedSettingsSectionTitle(sec.Section, loc);
        string autoName = BrulionRegistries.GetLocalizedSettingsSectionAutomationName(sec.Section, loc);
        Require(!string.IsNullOrWhiteSpace(title) && !string.IsNullOrWhiteSpace(autoName),
            $"Missing localized settings UIA metadata for '{sec.Id}' ({loc})");
    }
    foreach (string ctrlId in BrulionRegistries.RegisteredControlAutomationIds)
    {
        string label = BrulionRegistries.GetLocalizedControlLabel(ctrlId, loc);
        string autoName = BrulionRegistries.GetLocalizedControlAutomationName(ctrlId, loc);
        Require(!string.IsNullOrWhiteSpace(label) && !string.IsNullOrWhiteSpace(autoName),
            $"Missing localized control UIA metadata for '{ctrlId}' ({loc})");
    }
}
// Spot-check Polish diacritics & German established terms (docs/UI-COPY.md / contracts/i18n)
Require(BrulionRegistries.GetLocalizedDestinationTitle(BrulionDestinationKind.Gym, "pl") == "Siłownia", "PL Gym diacritic mismatch");
Require(BrulionRegistries.GetLocalizedDestinationTitle(BrulionDestinationKind.Attachments, "pl") == "Załączniki", "PL Attachments diacritic mismatch");
Require(BrulionRegistries.GetLocalizedDestinationTitle(BrulionDestinationKind.Flashcards, "de") == "Lernkarten", "DE Flashcards must use Lernkarten");
Require(BrulionRegistries.GetLocalizedSettingsSectionTitle(BrulionSettingsSectionId.Appearance, "pl") == "Wygląd", "PL Appearance diacritic mismatch");
Require(BrulionRegistries.GetLocalizedSettingsSectionTitle(BrulionSettingsSectionId.Security, "pl") == "Bezpieczeństwo", "PL Security diacritic mismatch");
Require(BrulionRegistries.GetLocalizedSettingsSectionTitle(BrulionSettingsSectionId.Shortcuts, "pl") == "Skróty klawiszowe", "PL Shortcuts diacritic mismatch");
Require(BrulionRegistries.GetLocalizedAuxiliaryTitle(BrulionAuxiliaryView.BackupsView, "pl") == "Kopie zapasowe", "PL Backups aux title mismatch");

// 2b. Automated XAML UIA Parity Audit (`MainWindow.xaml` parsed with XDocument)
static string LocateMainWindowXaml()
{
    string[] searchRoots = [Directory.GetCurrentDirectory(), AppContext.BaseDirectory];
    foreach (string root in searchRoots)
    {
        DirectoryInfo? dir = new(root);
        while (dir is not null)
        {
            string direct = Path.Combine(dir.FullName, "MainWindow.xaml");
            if (File.Exists(direct))
            {
                return direct;
            }
            string nested = Path.Combine(dir.FullName, "blood", "native-shells", "windows-winui3", "MainWindow.xaml");
            if (File.Exists(nested))
            {
                return nested;
            }
            dir = dir.Parent;
        }
    }
    throw new FileNotFoundException("Could not locate blood/native-shells/windows-winui3/MainWindow.xaml");
}

{
    string xamlPath = LocateMainWindowXaml();
    XDocument xamlDoc = XDocument.Load(xamlPath);
    Require(xamlDoc.Root is not null, "MainWindow.xaml root element missing");

    string? GetAttr(XElement el, string localName) =>
        el.Attributes().FirstOrDefault(a => string.Equals(a.Name.LocalName, localName, StringComparison.Ordinal))?.Value;

    var allElements = xamlDoc.Descendants().ToList();

    // Zero duplicate AutomationProperties.AutomationId values
    var seenIds = new HashSet<string>(StringComparer.Ordinal);
    var duplicateIds = new List<string>();
    var elementsByAutoId = new Dictionary<string, XElement>(StringComparer.Ordinal);
    foreach (XElement el in allElements)
    {
        string? autoId = GetAttr(el, "AutomationProperties.AutomationId");
        if (!string.IsNullOrWhiteSpace(autoId))
        {
            if (!seenIds.Add(autoId))
            {
                duplicateIds.Add(autoId);
            }
            else
            {
                elementsByAutoId[autoId] = el;
            }
        }
    }
    Require(duplicateIds.Count == 0, $"Duplicate AutomationId(s) in MainWindow.xaml: {string.Join(", ", duplicateIds)}");

    // 100% of interactive controls MUST have non-empty AutomationId AND Name
    string[] interactiveTypes =
    [
        "NavigationViewItem", "Button", "TextBox", "PasswordBox",
        "ToggleSwitch", "ComboBox", "ComboBoxItem", "ListBox", "ListBoxItem",
        "CheckBox", "Slider", "HyperlinkButton",
    ];
    var missingAutoId = new List<string>();
    var missingAutoName = new List<string>();
    foreach (XElement el in allElements)
    {
        if (!interactiveTypes.Contains(el.Name.LocalName, StringComparer.Ordinal))
        {
            continue;
        }
        string? autoId = GetAttr(el, "AutomationProperties.AutomationId");
        string? autoName = GetAttr(el, "AutomationProperties.Name");
        string label = GetAttr(el, "Name") ?? GetAttr(el, "Content") ?? GetAttr(el, "Tag") ?? el.Name.LocalName;
        if (string.IsNullOrWhiteSpace(autoId))
        {
            missingAutoId.Add($"{el.Name.LocalName}({label})");
        }
        if (string.IsNullOrWhiteSpace(autoName))
        {
            missingAutoName.Add($"{el.Name.LocalName}({autoId ?? label})");
        }
    }
    Require(missingAutoId.Count == 0, $"Interactive control(s) missing AutomationId: {string.Join(", ", missingAutoId)}");
    Require(missingAutoName.Count == 0, $"Interactive control(s) missing AutomationProperties.Name: {string.Join(", ", missingAutoName)}");

    // Every InfoBar and status/lock announcement banner MUST carry AutomationProperties.LiveSetting
    string[] validLiveSettings = ["Polite", "Assertive"];
    var infoBars = allElements.Where(e => e.Name.LocalName == "InfoBar").ToList();
    Require(infoBars.Count >= 4, $"Expected at least 4 InfoBar surfaces (cryptoTcb, failClosed, statusAnnouncement, appLock), got {infoBars.Count}");
    foreach (XElement ib in infoBars)
    {
        string? autoId = GetAttr(ib, "AutomationProperties.AutomationId");
        string? autoName = GetAttr(ib, "AutomationProperties.Name");
        string? live = GetAttr(ib, "AutomationProperties.LiveSetting");
        Require(!string.IsNullOrWhiteSpace(autoId) && !string.IsNullOrWhiteSpace(autoName), $"InfoBar missing AutomationId/Name: {ib}");
        Require(
            !string.IsNullOrWhiteSpace(live) && validLiveSettings.Contains(live, StringComparer.Ordinal),
            $"InfoBar '{autoId}' missing valid AutomationProperties.LiveSetting (Polite/Assertive), got '{live}'");
    }
    foreach (string liveSurfaceId in new[] { "banner.cryptoTcb", "banner.failClosed", "banner.statusAnnouncement", "banner.appLock", "lock.errorStatus", "status.message" })
    {
        Require(elementsByAutoId.TryGetValue(liveSurfaceId, out XElement? liveEl), $"Missing live status/lock surface '{liveSurfaceId}' in MainWindow.xaml");
        string? liveVal = GetAttr(liveEl!, "AutomationProperties.LiveSetting");
        Require(
            !string.IsNullOrWhiteSpace(liveVal) && validLiveSettings.Contains(liveVal, StringComparer.Ordinal),
            $"Surface '{liveSurfaceId}' missing AutomationProperties.LiveSetting, got '{liveVal}'");
    }

    // App Lock overlay controls must exist in MainWindow.xaml
    Require(elementsByAutoId.ContainsKey("overlay.appLock"), "Missing App Lock cover overlay 'overlay.appLock'");
    Require(elementsByAutoId.TryGetValue("lock.pinInput", out XElement? pinEl) && pinEl!.Name.LocalName == "PasswordBox", "Missing PasswordBox 'lock.pinInput'");
    Require(elementsByAutoId.TryGetValue("lock.unlockButton", out XElement? unlockEl) && unlockEl!.Name.LocalName == "Button", "Missing unlock Button 'lock.unlockButton'");

    // Escape + all 5 core keyboard accelerators MUST exist in MainWindow.xaml
    var accelerators = allElements
        .Where(e => e.Name.LocalName == "KeyboardAccelerator")
        .Select(e => (Key: GetAttr(e, "Key") ?? "", Modifiers: GetAttr(e, "Modifiers") ?? ""))
        .ToList();
    (string Key, string Modifiers)[] requiredAccelerators =
    [
        ("K", "Control"),
        ("N", "Control"),
        ("S", "Control"),
        ("F", "Control,Shift"),
        ("F11", ""),
        ("Escape", ""),
    ];
    foreach ((string reqKey, string reqMod) in requiredAccelerators)
    {
        Require(
            accelerators.Any(a => string.Equals(a.Key, reqKey, StringComparison.Ordinal)
                && string.Equals(a.Modifiers, reqMod, StringComparison.Ordinal)),
            $"Missing KeyboardAccelerator Key='{reqKey}' Modifiers='{reqMod}' in MainWindow.xaml");
    }

    // All 21 destinations, 6 auxiliary dialogs, and 20 settings sections MUST be wired with matching AutomationIds
    foreach (BrulionDestinationDescriptor dest in BrulionRegistries.Destinations)
    {
        Require(
            elementsByAutoId.TryGetValue(dest.AutomationId, out XElement? navEl)
                && navEl!.Name.LocalName == "NavigationViewItem",
            $"Destination '{dest.Id}' missing NavigationViewItem with AutomationId='{dest.AutomationId}' in MainWindow.xaml");
    }
    foreach (BrulionAuxiliaryDescriptor aux in BrulionRegistries.AuxiliaryViews)
    {
        Require(
            elementsByAutoId.TryGetValue(aux.AutomationId, out XElement? auxEl)
                && auxEl!.Name.LocalName == "Button",
            $"Auxiliary view '{aux.Id}' missing Button with AutomationId='{aux.AutomationId}' in MainWindow.xaml");
    }
    foreach (BrulionSettingsSectionDescriptor sec in BrulionRegistries.SettingsSections)
    {
        Require(
            elementsByAutoId.TryGetValue(sec.AutomationId, out XElement? secEl)
                && secEl!.Name.LocalName == "ListBoxItem",
            $"Settings section '{sec.Id}' missing ListBoxItem with AutomationId='{sec.AutomationId}' in MainWindow.xaml");
    }

    // Verify zero `unsafe` blocks across all WinUI 3 C# sources
    string winUiDir = Path.GetDirectoryName(xamlPath)!;
    foreach (string csFile in Directory.GetFiles(winUiDir, "*.cs"))
    {
        string src = File.ReadAllText(csFile);
        Require(
            !System.Text.RegularExpressions.Regex.IsMatch(src, @"\bunsafe\b"),
            $"Forbidden 'unsafe' keyword found in {Path.GetFileName(csFile)}");
    }

    // 2c. Automated No-Raw-JSON Display Audit (MainWindow.xaml + MainWindow.xaml.cs)
    var rawJsonBindings = new List<string>();
    var rawJsonBindingRegex = new System.Text.RegularExpressions.Regex(@"\b[A-Za-z0-9_]*Json\b");
    foreach (XElement el in allElements)
    {
        foreach (XAttribute attr in el.Attributes())
        {
            if (rawJsonBindingRegex.IsMatch(attr.Value))
            {
                rawJsonBindings.Add($"{el.Name.LocalName}.{attr.Name.LocalName}=\"{attr.Value}\"");
            }
        }
    }
    Require(
        rawJsonBindings.Count == 0,
        $"Raw *Json binding(s) forbidden in MainWindow.xaml: {string.Join("; ", rawJsonBindings)}");

    Require(
        !elementsByAutoId.ContainsKey("panel.activeViewPayload"),
        "Single raw payload TextBlock 'panel.activeViewPayload' must be replaced with dedicated domain views");
    Require(
        !elementsByAutoId.ContainsKey("settings.sectionJson"),
        "Raw settings JSON dump 'settings.sectionJson' must be replaced with structured controls");

    foreach (string interactiveListId in new[] { "pane.pageTree", "inspector.tasks", "inspector.events" })
    {
        Require(
            elementsByAutoId.TryGetValue(interactiveListId, out XElement? listEl)
                && listEl!.Name.LocalName != "TextBlock",
            $"'{interactiveListId}' must be an interactive list/tree control, not a raw TextBlock");
    }

    string[] requiredDomainPanelIds =
    [
        "view.allPages", "view.search", "view.tags", "view.calendar", "view.tasks",
        "view.flashcards", "view.habits", "view.gym", "view.bases", "view.canvas",
        "view.graph", "view.attachments", "view.agents", "view.projects",
        "view.extensions", "view.extension", "view.pdf", "view.webViewer", "view.settings",
    ];
    foreach (string panelId in requiredDomainPanelIds)
    {
        Require(
            elementsByAutoId.ContainsKey(panelId),
            $"Missing dedicated interactive domain view panel '{panelId}' in MainWindow.xaml");
    }

    string mainCsPath = Path.Combine(winUiDir, "MainWindow.xaml.cs");
    string mainCsSrc = File.ReadAllText(mainCsPath);
    Require(
        !System.Text.RegularExpressions.Regex.IsMatch(mainCsSrc, @"\bresp\.Json\b"),
        "MainWindow.xaml.cs must not dump raw resp.Json into ContentDialogs or UI controls");
    Require(
        !System.Text.RegularExpressions.Regex.IsMatch(mainCsSrc, @"Content\s*=\s*.*Json\b"),
        "MainWindow.xaml.cs must not assign raw *Json content into ContentDialog.Content");

    // 2d. Wave 1 UIA & EN/PL/DE Control Catalog Audit
    string[] wave1ControlIds =
    [
        "editor.modeToggle", "outliner.list", "outliner.blockEditInput", "outliner.applyEditButton",
        "outliner.indentButton", "outliner.outdentButton", "outliner.moveUpButton", "outliner.moveDownButton",
        "outliner.foldButton", "outliner.insertButton", "outliner.deleteButton", "outliner.linksList",
        "bases.filterInput", "bases.sortColumnPicker", "bases.sortDirButton", "bases.newRowInput",
        "bases.addRowButton", "bases.cellColumnPicker", "bases.cellValueInput", "bases.applyCellButton",
        "bases.deleteRowButton", "bases.saveButton", "bases.errorBanner",
        "pdf.prevPageButton", "pdf.nextPageButton", "pdf.zoomOutButton", "pdf.zoomInButton",
        "pdf.renderButton", "pdf.renderStatus", "pdf.renderSurface",
    ];
    foreach (string id in wave1ControlIds)
    {
        Require(elementsByAutoId.ContainsKey(id), $"Missing Wave 1 control AutomationId='{id}' in MainWindow.xaml");
        Require(
            BrulionRegistries.TryGetControlCopy(id, out BrulionLocalizedControlCopy? copy)
                && !string.IsNullOrWhiteSpace(copy.Label.En)
                && !string.IsNullOrWhiteSpace(copy.Label.Pl)
                && !string.IsNullOrWhiteSpace(copy.Label.De)
                && !string.IsNullOrWhiteSpace(copy.AutomationName.En)
                && !string.IsNullOrWhiteSpace(copy.AutomationName.Pl)
                && !string.IsNullOrWhiteSpace(copy.AutomationName.De)
                && !string.IsNullOrWhiteSpace(copy.HelpText.En)
                && !string.IsNullOrWhiteSpace(copy.HelpText.Pl)
                && !string.IsNullOrWhiteSpace(copy.HelpText.De),
            $"Wave 1 control '{id}' missing complete EN/PL/DE localized copy in BrulionRegistries");
    }
    Require(elementsByAutoId.ContainsKey("outliner.taskToggleCheckBox"), "Missing outliner.taskToggleCheckBox in MainWindow.xaml");
    Require(elementsByAutoId.ContainsKey("pdf.pageIndicator"), "Missing pdf.pageIndicator in MainWindow.xaml");
    Require(elementsByAutoId.ContainsKey("pdf.zoomLabel"), "Missing pdf.zoomLabel in MainWindow.xaml");
    Require(
        elementsByAutoId.TryGetValue("bases.errorBanner", out XElement? basesErrEl)
            && string.Equals(GetAttr(basesErrEl!, "AutomationProperties.LiveSetting"), "Assertive", StringComparison.Ordinal),
        "bases.errorBanner InfoBar must use Assertive LiveSetting");
    Require(
        elementsByAutoId.TryGetValue("pdf.renderStatus", out XElement? pdfStatEl)
            && string.Equals(GetAttr(pdfStatEl!, "AutomationProperties.LiveSetting"), "Polite", StringComparison.Ordinal),
        "pdf.renderStatus InfoBar must use Polite LiveSetting");

    // 2e. Wave 2 UIA & EN/PL/DE Control Catalog Audit
    string[] wave2XamlControlIds =
    [
        "canvas.zoomOutButton", "canvas.zoomInButton", "canvas.resetViewportButton",
        "canvas.panLeftButton", "canvas.panRightButton", "canvas.panUpButton", "canvas.panDownButton",
        "canvas.addNodeInput", "canvas.addNodeButton", "canvas.moveSelectedButton",
        "canvas.deleteSelectedButton", "canvas.activateSelectedButton", "canvas.saveButton",
        "canvas.errorBanner", "canvas.surface", "canvas.zoomLabel",
        "graph.zoomOutButton", "graph.zoomInButton", "graph.resetViewportButton",
        "graph.activateNodeButton", "graph.surface", "graph.zoomLabel",
        "extension.renderViewButton", "extension.viewActionInput", "extension.viewActionButton",
        "extension.viewErrorBanner", "extension.viewSurface",
        "projects.diffFilePicker", "projects.diffList", "projects.diffErrorBanner",
        "projects.ptyOpenButton", "projects.ptyReadButton", "projects.ptyResizeButton", "projects.ptyCloseButton",
        "projects.ptyInput", "projects.ptySendButton", "projects.ptyOutputList", "projects.ptyStatusBanner",
    ];
    string[] wave2DialogControlIds =
    [
        "aux.drawing.toolPicker", "aux.drawing.textInput", "aux.drawing.undoButton",
        "aux.drawing.redoButton", "aux.drawing.deleteButton",
    ];
    foreach (string id in wave2XamlControlIds)
    {
        Require(elementsByAutoId.ContainsKey(id), $"Missing Wave 2 control AutomationId='{id}' in MainWindow.xaml");
    }
    foreach (string id in wave2XamlControlIds.Concat(wave2DialogControlIds))
    {
        Require(
            BrulionRegistries.TryGetControlCopy(id, out BrulionLocalizedControlCopy? copy)
                && !string.IsNullOrWhiteSpace(copy.Label.En)
                && !string.IsNullOrWhiteSpace(copy.Label.Pl)
                && !string.IsNullOrWhiteSpace(copy.Label.De)
                && !string.IsNullOrWhiteSpace(copy.AutomationName.En)
                && !string.IsNullOrWhiteSpace(copy.AutomationName.Pl)
                && !string.IsNullOrWhiteSpace(copy.AutomationName.De)
                && !string.IsNullOrWhiteSpace(copy.HelpText.En)
                && !string.IsNullOrWhiteSpace(copy.HelpText.Pl)
                && !string.IsNullOrWhiteSpace(copy.HelpText.De),
            $"Wave 2 control '{id}' missing complete EN/PL/DE localized copy in BrulionRegistries");
    }
}

// 3. Live ViewModel + Polish UTF-8 round-trips + CRUD across Notes, Journal, Tasks, Habits,
//    Flashcards, Gym, Bases, Graph, Canvas, Search, and Backups
using var vm = BrulionViewModel.CreateInMemory(BrulionPlatform.Windows);
const string polishNotePath = "Projekty/Łódź-Zażółć.md";
const string polishLinkedNotePath = "Projekty/Gdańsk-Żółw.md";
const string polishContent =
    "---\nstatus: aktywny\n---\n# Zażółć gęślą jaźń\nZobacz [[Gdańsk-Żółw]] #łódź\n- [ ] Zweryfikować mostek P/Invoke ąćęłńóśźż\n";

string vc = vm.CreateVault("/notatki-łódź-winui3");
Require(vc.Contains("\"open\":true", StringComparison.Ordinal), $"vault.create failed: {vc}");

// 3a. Notes CRUD
string pc = vm.CreatePage(polishNotePath, polishContent);
Require(pc.Contains("Łódź-Zażółć.md", StringComparison.Ordinal), $"page.create failed: {pc}");
_ = vm.CreatePage(polishLinkedNotePath, "# Gdańsk Żółw\nPowiązane z [[Łódź-Zażółć]]\n");
Require(vm.TreeJson.Contains("Łódź-Zażółć.md", StringComparison.Ordinal), "tree.list missing Polish page");
Require(vm.TreeJson.Contains("Gdańsk-Żółw.md", StringComparison.Ordinal), "tree.list missing linked Polish page");

string pr = vm.ReadPage(polishNotePath);
Require(pr.Contains("ąćęłńóśźż", StringComparison.Ordinal), $"page.read lost Polish UTF-8: {pr}");

_ = vm.ReadPage(polishNotePath);
vm.EditorContent = polishContent + "\nDodatkowa linia: ćma, źrebię, łąka.";
string saved = vm.SaveActivePage();
Require(saved.Contains("Łódź-Zażółć.md", StringComparison.Ordinal), $"SaveActivePage failed: {saved}");

// 3a-ii. Dirty-buffer protection, ReadPage sync, tasks.add guard, save-failure refusal, & Windows path normalization
_ = vm.CreatePage("DirtyAlpha.md", "# DirtyAlpha\nPoczątek\n");
_ = vm.CreatePage("CleanBeta.md", "# CleanBeta\nInna notatka\n");
_ = vm.ReadPage("DirtyAlpha.md");
Require(
    vm.EditorContent.Contains("Początek", StringComparison.Ordinal) && !vm.IsEditorDirty,
    $"ReadPage must load target page content into EditorContent cleanly, got '{vm.EditorContent}' dirty={vm.IsEditorDirty}");
vm.EditorContent = "# DirtyAlpha\nZażółć gęślą jaźń — niezapisane zmiany\n";
Require(vm.IsEditorDirty, "Editing EditorContent must mark IsEditorDirty=true");
Require(
    vm.TrayAndQuit.WindowHoldCount >= 1UL,
    $"Editing EditorContent without saving must arm window hold, got WindowHoldCount={vm.TrayAndQuit.WindowHoldCount}");
BrulionRpcResponse dirtyQuitCheck = vm.RequestQuitWithGuard(forceDiscard: false);
Require(
    BrulionTrayAndQuitCoordinator.IsCloseConfirmationRequired(dirtyQuitCheck),
    $"Dirty editor must require quit confirmation, got: {dirtyQuitCheck}");

// Adding a task to today's journal MUST NOT discard unsaved edits in DirtyAlpha.md
BrulionRpcResponse taskToJournal = vm.AddTask("Zadanie do dziennika bez utraty bufora");
Require(taskToJournal.IsOk, $"AddTask to today's journal failed: {taskToJournal}");
Require(
    vm.ActivePageId == "DirtyAlpha.md"
        && vm.IsEditorDirty
        && vm.EditorContent.Contains("Zażółć gęślą jaźń — niezapisane zmiany", StringComparison.Ordinal),
    "AddTask to today's journal must leave DirtyAlpha.md unsaved buffer intact");

// Adding a task to the active dirty page MUST flush edits first and preserve both edits and new task
BrulionRpcResponse taskToActive = vm.AddTask("Zadanie w aktywnej notatce ąćęłńóśźż", "DirtyAlpha.md");
Require(taskToActive.IsOk, $"AddTask to active dirty page failed: {taskToActive}");
Require(
    !vm.IsEditorDirty
        && vm.EditorContent.Contains("Zażółć gęślą jaźń — niezapisane zmiany", StringComparison.Ordinal)
        && vm.EditorContent.Contains("Zadanie w aktywnej notatce ąćęłńóśźż", StringComparison.Ordinal),
    $"AddTask to active dirty page lost edits or new task: '{vm.EditorContent}'");

// Switching pages while dirty MUST flush dirty edits instead of silently losing them
vm.EditorContent = vm.EditorContent + "\nDruga niezapisana linia — żółw\n";
Require(vm.IsEditorDirty, "Second edit must mark IsEditorDirty=true");
_ = vm.ReadPage("CleanBeta.md");
Require(
    vm.ActivePageId == "CleanBeta.md" && !vm.IsEditorDirty && vm.EditorContent.Contains("Inna notatka", StringComparison.Ordinal),
    "Switching to CleanBeta.md failed to update ActivePageId/EditorContent cleanly");
BrulionRpcResponse dirtyFlushedCheck = vm.CallRawRpc("page.read", "{\"pageId\":\"DirtyAlpha.md\"}");
Require(
    dirtyFlushedCheck.IsOk && dirtyFlushedCheck.Json.Contains("Druga niezapisana linia — żółw", StringComparison.Ordinal),
    $"Switching pages silently dropped unsaved edits in DirtyAlpha.md: {dirtyFlushedCheck}");

// Refusal of silent data loss when save fails: switching, creating, opening journal, or active tasks.add MUST refuse!
_ = vm.ReadPage("DirtyAlpha.md");
const string protectedUnsaved = "# DirtyAlpha\nKrytyczna nieutracona treść ąćęłńóśźż\n";
vm.EditorContent = protectedUnsaved;
Require(vm.IsEditorDirty && vm.TrayAndQuit.WindowHoldCount >= 1UL, "Dirty state must be armed before save-failure check");
vm.SavePageOverride = (_, _) => new BrulionRpcResponse(BrulionStatus.RpcError, "{\"code\":\"io_error\",\"message\":\"Simulated disk full\"}");
try
{
    bool switchThrew = false;
    try { _ = vm.ReadPage("CleanBeta.md"); } catch (BrulionFfiException) { switchThrew = true; }
    Require(switchThrew, "ReadPage MUST throw instead of silently discarding dirty edits when save fails");
    Require(vm.ActivePageId == "DirtyAlpha.md" && vm.IsEditorDirty && vm.EditorContent == protectedUnsaved,
        "Failed save during page switch must keep ActivePageId, IsEditorDirty, and EditorContent intact");

    bool createThrew = false;
    try { _ = vm.CreatePage("ShouldNotSwitch.md", "# Nope\n"); } catch (BrulionFfiException) { createThrew = true; }
    Require(createThrew && vm.ActivePageId == "DirtyAlpha.md" && vm.EditorContent == protectedUnsaved,
        "CreatePage MUST refuse silent data loss when dirty flush fails");

    bool journalThrew = false;
    try { _ = vm.OpenJournal("2026-12-29"); } catch (BrulionFfiException) { journalThrew = true; }
    Require(journalThrew && vm.ActivePageId == "DirtyAlpha.md" && vm.EditorContent == protectedUnsaved,
        "OpenJournal MUST refuse silent data loss when dirty flush fails");

    bool activeTaskThrew = false;
    try { _ = vm.AddTask("Should not clobber", "DirtyAlpha.md"); } catch (BrulionFfiException) { activeTaskThrew = true; }
    Require(activeTaskThrew && vm.ActivePageId == "DirtyAlpha.md" && vm.EditorContent == protectedUnsaved,
        "AddTask on active dirty page MUST refuse silent data loss when flush fails");

    Require(
        BrulionTrayAndQuitCoordinator.IsCloseConfirmationRequired(vm.RequestQuitWithGuard(forceDiscard: false)),
        "Quit guard must remain armed after failed save");
}
finally
{
    vm.SavePageOverride = null;
}
_ = vm.SaveActivePage();
Require(!vm.IsEditorDirty && vm.TrayAndQuit.WindowHoldCount == 0UL, "Saving after recovery must clear dirty flag and window hold");
Require(vm.LiveAnnouncementText.Contains("DirtyAlpha.md", StringComparison.Ordinal),
    $"SaveActivePage must emit live save confirmation announcement, got '{vm.LiveAnnouncementText}'");

// Windows backslash relative path normalization (`\` -> `/`) with Polish UTF-8 filename + traversal rejection
string winSlashCreated = vm.CreatePage("Projekty\\Żółć i gęś.md", "# Żółć i gęś\nŚcieżka Windows z polskimi znakami ąćęłńóśźż\n");
Require(
    winSlashCreated.Contains("Żółć i gęś.md", StringComparison.Ordinal),
    $"CreatePage with Windows backslash path failed: {winSlashCreated}");
string winSlashRead = vm.ReadPage("Projekty\\Żółć i gęś.md");
Require(
    winSlashRead.Contains("Ścieżka Windows z polskimi znakami ąćęłńóśźż", StringComparison.Ordinal),
    $"ReadPage with Windows backslash path failed: {winSlashRead}");
bool traversalRejected = false;
try { _ = BrulionViewModel.NormalizeNotePath("..\\secret.md"); } catch (ArgumentException) { traversalRejected = true; }
Require(traversalRejected, "NormalizeNotePath MUST reject '..' traversal segments");

// 3b. Search CRUD (Polish diacritics)
string sq = vm.Search("Zażółć");
Require(sq.Contains("Łódź-Zażółć.md", StringComparison.Ordinal), $"search.query missed Polish page: {sq}");
string sqBody = vm.Search("źrebię");
Require(sqBody.Contains("Łódź-Zażółć.md", StringComparison.Ordinal), $"search.query missed updated Polish body: {sqBody}");

// 3c. Journal CRUD
string jDay = vm.OpenJournal("2026-12-26");
Require(jDay.Contains("2026-12-26", StringComparison.Ordinal), $"journal.dayPage failed: {jDay}");
BrulionRpcResponse jCap = vm.CallRawRpc("journal.capture", "{\"text\":\"Kupić żółty miód w Łodzi ąćęłńóśźż\"}");
Require(jCap.IsOk && jCap.Json.Contains("żółty miód", StringComparison.Ordinal), $"journal.capture lost Polish UTF-8: {jCap}");
BrulionRpcResponse jList = vm.CallRawRpc("journal.list", "{}");
Require(jList.IsOk && jList.Json.Contains("2026-12-26", StringComparison.Ordinal), $"journal.list missing journal day: {jList}");

// 3d. Tasks CRUD
BrulionRpcResponse tAdd = vm.CallRawRpc(
    "tasks.add",
    $"{{\"pageId\":\"{BrulionViewModel.EscapeJson(polishLinkedNotePath)}\",\"text\":\"Sprawdzić zażółć ąćęłńóśźż\"}}");
Require(tAdd.IsOk && tAdd.Json.Contains("Sprawdzić zażółć", StringComparison.Ordinal), $"tasks.add failed: {tAdd}");
ulong addedTaskLine;
using (JsonDocument tDoc = JsonDocument.Parse(tAdd.Json))
{
    addedTaskLine = tDoc.RootElement.GetProperty("line_idx").GetUInt64();
}
string tt = vm.ToggleTask(polishLinkedNotePath, addedTaskLine);
Require(tt.Contains("\"completed\":true", StringComparison.Ordinal), $"tasks.toggle did not complete task: {tt}");
BrulionRpcResponse tList = vm.CallRawRpc("tasks.list", "{\"includeDone\":true}");
Require(tList.IsOk && tList.Json.Contains("Sprawdzić zażółć ąćęłńóśźż", StringComparison.Ordinal), $"tasks.list missing Polish task: {tList}");

// 3e. Habits CRUD (create -> log -> summary -> toggle -> update -> delete)
BrulionRpcResponse hCreate = vm.CallRawRpc("habits.create", "{\"name\":\"Ćwiczenia Łódź\",\"schedule\":\"daily\"}");
Require(hCreate.IsOk && hCreate.Json.Contains("Ćwiczenia Łódź", StringComparison.Ordinal), $"habits.create failed: {hCreate}");
BrulionRpcResponse hLog = vm.CallRawRpc("habits.log", "{\"name\":\"Ćwiczenia Łódź\",\"date\":\"2026-12-26\",\"value\":\"20m\"}");
Require(
    hLog.IsOk
        && hLog.Json.Contains("\"total_checks\":1", StringComparison.Ordinal)
        && hLog.Json.Contains("\"longest_streak\":1", StringComparison.Ordinal),
    $"habits.log check/streak mismatch: {hLog}");
BrulionRpcResponse hSum = vm.CallRawRpc("habits.summary", "{}");
Require(hSum.IsOk && hSum.Json.Contains("Ćwiczenia Łódź", StringComparison.Ordinal), $"habits.summary missing Polish habit: {hSum}");
BrulionRpcResponse hTog = vm.CallRawRpc("habits.toggle", "{\"name\":\"Ćwiczenia Łódź\",\"date\":\"2026-12-26\"}");
Require(
    hTog.IsOk
        && hTog.Json.Contains("\"total_checks\":0", StringComparison.Ordinal)
        && hTog.Json.Contains("\"longest_streak\":0", StringComparison.Ordinal),
    $"habits.toggle did not clear check: {hTog}");
BrulionRpcResponse hUpd = vm.CallRawRpc("habits.update", "{\"name\":\"Ćwiczenia Łódź\",\"newName\":\"Czytanie żółwi\",\"schedule\":\"weekdays\"}");
Require(hUpd.IsOk && hUpd.Json.Contains("Czytanie żółwi", StringComparison.Ordinal), $"habits.update failed: {hUpd}");
BrulionRpcResponse hDel = vm.CallRawRpc("habits.delete", "{\"name\":\"Czytanie żółwi\"}");
Require(hDel.IsOk, $"habits.delete failed: {hDel}");
using (JsonDocument hDelDoc = JsonDocument.Parse(hDel.Json))
{
    Require(
        hDelDoc.RootElement.GetProperty("summaries").GetArrayLength() == 0,
        $"habits.delete did not remove habit from summaries: {hDel.Json}");
}

// 3f. Flashcards CRUD (note-backed Polish card -> due -> stats -> review)
_ = vm.CreatePage("Fiszki/Łódź.md", "#fiszki/łódź\nCo znaczy zażółć? :: Polski pangram ąćęłńóśźż\n");
BrulionRpcResponse fDue = vm.CallRawRpc("flashcards.due", "{}");
Require(fDue.IsOk && fDue.Json.Contains("zażółć", StringComparison.Ordinal), $"flashcards.due missing Polish card: {fDue}");
string cardId;
using (JsonDocument fDoc = JsonDocument.Parse(fDue.Json))
{
    Require(fDoc.RootElement.GetArrayLength() >= 1, $"Expected >= 1 due card, got: {fDue.Json}");
    cardId = fDoc.RootElement[0].GetProperty("id").GetString() ?? "";
}
Require(!string.IsNullOrEmpty(cardId), "flashcards.due returned empty card id");
BrulionRpcResponse fStats = vm.CallRawRpc("flashcards.stats", "{}");
Require(fStats.IsOk && fStats.Json.Contains("\"total\":1", StringComparison.Ordinal), $"flashcards.stats mismatch: {fStats}");
BrulionRpcResponse fRev = vm.CallRawRpc("flashcards.review", $"{{\"cardId\":\"{BrulionViewModel.EscapeJson(cardId)}\",\"grade\":\"Good\"}}");
Require(fRev.IsOk && fRev.Json.Contains("interval_days", StringComparison.Ordinal), $"flashcards.review failed: {fRev}");

// 3g. Gym CRUD (startPlan -> logSet -> logWeight -> summary)
BrulionRpcResponse gPlan = vm.CallRawRpc("gym.startPlan", "{\"plan\":\"Siłownia Łódź\",\"date\":\"2026-12-26\"}");
Require(gPlan.IsOk && gPlan.Json.Contains("path", StringComparison.Ordinal), $"gym.startPlan failed: {gPlan}");
BrulionRpcResponse gSet = vm.CallRawRpc("gym.logSet", "{\"exercise\":\"Przysiad żółw\",\"weightKg\":100.0,\"reps\":5,\"sets\":5,\"date\":\"2026-12-26\"}");
Require(gSet.IsOk, $"gym.logSet failed: {gSet}");
using (JsonDocument gSetDoc = JsonDocument.Parse(gSet.Json))
{
    Require(gSetDoc.RootElement.GetProperty("session_count").GetUInt64() >= 1UL, $"gym.logSet expected session_count >= 1: {gSet.Json}");
}
BrulionRpcResponse gWeight = vm.CallRawRpc("gym.logWeight", "{\"weightKg\":82.4,\"date\":\"2026-12-26\"}");
Require(gWeight.IsOk && gWeight.Json.Contains("\"count\":1", StringComparison.Ordinal), $"gym.logWeight failed: {gWeight}");
BrulionRpcResponse gSum = vm.CallRawRpc("gym.summary", "{}");
Require(gSum.IsOk, $"gym.summary failed: {gSum}");
using (JsonDocument gSumDoc = JsonDocument.Parse(gSum.Json))
{
    Require(gSumDoc.RootElement.GetProperty("session_count").GetUInt64() >= 1UL, $"gym.summary expected session_count >= 1: {gSum.Json}");
}

// 3h. Bases CRUD (save -> list -> evaluate -> saveCells)
const string baseYaml = "views:\n  - type: table\n    name: Łódź\n    order:\n      - file.name\n      - status\n";
BrulionRpcResponse bSave = vm.CallRawRpc(
    "bases.save",
    $"{{\"path\":\"projekty-łódź.base\",\"yaml\":\"{BrulionViewModel.EscapeJson(baseYaml)}\"}}");
Require(bSave.IsOk && bSave.Json.Contains("\"view_count\":1", StringComparison.Ordinal), $"bases.save failed: {bSave}");
BrulionRpcResponse bList = vm.CallRawRpc("bases.list", "{}");
Require(bList.IsOk && bList.Json.Contains("projekty-łódź.base", StringComparison.Ordinal), $"bases.list missing Polish base: {bList}");
BrulionRpcResponse bEval = vm.CallRawRpc("bases.evaluate", "{\"path\":\"projekty-łódź.base\"}");
Require(bEval.IsOk && bEval.Json.Contains("rows", StringComparison.Ordinal), $"bases.evaluate failed: {bEval}");
BrulionRpcResponse bCells = vm.CallRawRpc(
    "bases.saveCells",
    $"{{\"pageId\":\"{BrulionViewModel.EscapeJson(polishNotePath)}\",\"key\":\"status\",\"value\":\"gotowe-żółć\"}}");
Require(bCells.IsOk && bCells.Json.Contains("gotowe-żółć", StringComparison.Ordinal), $"bases.saveCells lost Polish UTF-8: {bCells}");

// 3i. Graph verification (linked Polish notes -> nodes & edges)
BrulionRpcResponse gData = vm.CallRawRpc("graph.data", "{}");
Require(
    gData.IsOk
        && gData.Json.Contains("Łódź-Zażółć", StringComparison.Ordinal)
        && gData.Json.Contains("Gdańsk-Żółw", StringComparison.Ordinal)
        && gData.Json.Contains("\"edges\":[{", StringComparison.Ordinal),
    $"graph.data missing Polish nodes/edges: {gData}");

// 3j. Canvas CRUD (save -> list -> read)
const string canvasPayload = "{\"nodes\":[{\"id\":\"n1\",\"type\":\"text\",\"x\":0,\"y\":0,\"width\":220,\"height\":100,\"text\":\"Tablica Łódź ąćęłńóśźż\"}],\"edges\":[]}";
BrulionRpcResponse cSave = vm.CallRawRpc(
    "canvas.save",
    $"{{\"path\":\"Tablica-Łódź.canvas\",\"json\":\"{BrulionViewModel.EscapeJson(canvasPayload)}\"}}");
Require(cSave.IsOk, $"canvas.save failed: {cSave}");
BrulionRpcResponse cList = vm.CallRawRpc("canvas.list", "{}");
Require(cList.IsOk && cList.Json.Contains("Tablica-Łódź.canvas", StringComparison.Ordinal), $"canvas.list missing Polish canvas: {cList}");
BrulionRpcResponse cRead = vm.CallRawRpc("canvas.read", "{\"path\":\"Tablica-Łódź.canvas\"}");
Require(cRead.IsOk && cRead.Json.Contains("Tablica Łódź ąćęłńóśźż", StringComparison.Ordinal), $"canvas.read lost Polish UTF-8: {cRead}");

// 3k. Backups CRUD (create -> list)
BrulionRpcResponse bkpCreate = vm.Auxiliary.CreateBackup();
Require(bkpCreate.IsOk && bkpCreate.Json.Contains("id", StringComparison.Ordinal), $"backups.create failed: {bkpCreate}");
BrulionRpcResponse bkpList = vm.Auxiliary.ListBackups();
Require(bkpList.IsOk && bkpList.Json.Length > 2, $"backups.list empty after create: {bkpList}");

// 4. All 21 DestinationKind views navigated live against libbrulion_blood.so
foreach (BrulionDestinationDescriptor dest in vm.Destinations)
{
    BrulionRpcResponse resp = vm.NavigateTo(dest.Kind, dest.Kind == BrulionDestinationKind.Page ? polishNotePath : null);
    Require(
        IsExpectedDestinationResponse(dest.Kind, resp),
        $"Destination '{dest.Id}' ({dest.PrimaryBackingCall}) returned unexpected response: {resp}");
    Require(
        vm.ActiveDestinationKind == dest.Kind && vm.ActiveDestination == dest.Id,
        $"ActiveDestination did not update to '{dest.Id}'");
    if (dest.Kind == BrulionDestinationKind.WebViewer)
    {
        Require(
            vm.LastFailClosedNotice.Contains("host_tls_required", StringComparison.Ordinal),
            $"WebViewer must surface honest host_tls_required notice, got '{vm.LastFailClosedNotice}'");
        Require(vm.NavigateTo(BrulionDestinationKind.Journal).IsOk, "Follow-up navigation to Journal failed");
        Require(
            string.IsNullOrEmpty(vm.LastFailClosedNotice),
            $"LastFailClosedNotice must clear on OK navigation, got '{vm.LastFailClosedNotice}'");
    }
}

// 5. All 20 SettingsSectionId sections selected live against libbrulion_blood.so
foreach (BrulionSettingsSectionDescriptor sec in vm.SettingsSections)
{
    BrulionSettingsSectionSnapshot snap = vm.SelectSettingsSection(sec.Section);
    Require(vm.ActiveSettingsSection == sec.Section, $"ActiveSettingsSection mismatch for '{sec.Id}'");
    if (sec.Section == BrulionSettingsSectionId.Android)
    {
        Require(
            snap.IsAndroidOnly && vm.ActiveSectionIsAndroidOnly && snap.DisplaySummary.Contains("Android-only", StringComparison.Ordinal),
            $"android settings section must honestly report Android-only: {snap}");
    }
    else if (sec.Section == BrulionSettingsSectionId.Security)
    {
        Require(
            snap.Response.IsDelegatedToRustFfi,
            $"security settings section must fail closed with delegate_rust_ffi: {snap.Response}");
    }
    else
    {
        Require(
            snap.Response.IsOk,
            $"settings section '{sec.Id}' failed unexpectedly: {snap.Response}");
    }
}

// 6. All 6 Auxiliary workflows exercised live
BrulionRpcResponse startResp = vm.OpenAuxiliary(BrulionAuxiliaryView.StartView);
Require(startResp.IsOk && startResp.Json.Contains("delegate_rust_ffi", StringComparison.Ordinal), $"StartView failed: {startResp}");
vm.CloseAuxiliary();

BrulionRpcResponse introResp = vm.OpenAuxiliary(BrulionAuxiliaryView.IntroView);
Require(introResp.IsOk, $"IntroView failed: {introResp}");
vm.CloseAuxiliary();

// DrawingBoard real stroke serialization, save, list, and read round-trip
BrulionRpcResponse drawOpen = vm.OpenAuxiliary(BrulionAuxiliaryView.DrawingBoard);
Require(drawOpen.IsOk, $"DrawingBoard open failed: {drawOpen}");
BrulionDrawingStroke[] strokes =
[
    new("szkic-łódź-1", BrulionThemeTokens.Nocny2Accent, 2.5, [new(10, 20), new(42.5, 64), new(90, 120)]),
];
BrulionRpcResponse drawSave = vm.Auxiliary.SaveStrokes("Szkic-Łódź.drawing.json", BrulionThemeTokens.Nocny2Bg, strokes);
Require(drawSave.IsOk, $"DrawingBoard SaveStrokes failed: {drawSave}");
BrulionRpcResponse drawList = vm.Auxiliary.ListDrawings();
Require(drawList.IsOk && drawList.Json.Contains("Szkic-Łódź.drawing.json", StringComparison.Ordinal), $"drawing.list missing saved sketch: {drawList}");
BrulionRpcResponse drawRead = vm.Auxiliary.ReadDrawing("Szkic-Łódź.drawing.json");
Require(
    drawRead.IsOk
        && drawRead.Json.Contains("\"kind\":\"Freedraw\"", StringComparison.Ordinal)
        && drawRead.Json.Contains("szkic-łódź-1", StringComparison.Ordinal)
        && drawRead.Json.Contains("\"width\":80.0", StringComparison.Ordinal)
        && drawRead.Json.Contains("\"height\":100.0", StringComparison.Ordinal),
    $"drawing.read lost stroke data: {drawRead}");
vm.CloseAuxiliary();

// ScanView honest fail-closed host codec boundaries
BrulionRpcResponse scanOpen = vm.OpenAuxiliary(BrulionAuxiliaryView.ScanView);
Require(scanOpen.RequiresHostRuntime, $"ScanView detect corners must fail closed with host runtime required: {scanOpen}");
BrulionRpcResponse scanPdf = vm.Auxiliary.ExportScanToPdf("skan.pdf");
Require(scanPdf.RequiresHostRuntime && scanPdf.Json.Contains("host_pdf_codec_required", StringComparison.Ordinal), $"docscan_to_pdf must fail closed with host_pdf_codec_required: {scanPdf}");
vm.CloseAuxiliary();

// BackupsView real snapshot create + list
BrulionRpcResponse backupOpen = vm.OpenAuxiliary(BrulionAuxiliaryView.BackupsView);
Require(backupOpen.IsOk, $"BackupsView open failed: {backupOpen}");
BrulionRpcResponse backupCreate = vm.Auxiliary.CreateBackup();
Require(backupCreate.IsOk, $"backups.create failed: {backupCreate}");
BrulionRpcResponse backupList = vm.Auxiliary.ListBackups();
Require(backupList.IsOk && backupList.Json.Length > 2, $"backups.list returned empty after create: {backupList}");
vm.CloseAuxiliary();

// LogsView real diagnostic log append + read (Polish UTF-8) + clear
BrulionRpcResponse logWrite = vm.Auxiliary.LogEvent("info", "winui3", "Test żółtego logu ąćęłńóśźż");
Require(logWrite.IsOk, $"diag_log_event failed: {logWrite}");
BrulionRpcResponse logOpen = vm.OpenAuxiliary(BrulionAuxiliaryView.LogsView);
Require(logOpen.IsOk && logOpen.Json.Contains("Test żółtego logu ąćęłńóśźż", StringComparison.Ordinal), $"diag_get_logs lost Polish UTF-8: {logOpen}");
BrulionRpcResponse logClear = vm.Auxiliary.ClearLogs();
Require(logClear.IsOk, $"diag_clear_logs failed: {logClear}");
BrulionRpcResponse logsAfterClear = vm.Auxiliary.GetLogs();
Require(logsAfterClear.IsOk && !logsAfterClear.Json.Contains("Test żółtego logu", StringComparison.Ordinal), $"Logs were not cleared: {logsAfterClear}");
vm.CloseAuxiliary();

// 6b. Auxiliary dialogs & command palette Escape dismissal + focus target tracking across all 6 aux views
_ = vm.NavigateTo(BrulionDestinationKind.Page, polishNotePath);
Require(vm.FocusTargetAutomationId == "editor.body", $"Expected initial editor focus, got '{vm.FocusTargetAutomationId}'");
foreach (BrulionAuxiliaryDescriptor auxDesc in vm.AuxiliaryViews)
{
    _ = vm.OpenAuxiliary(auxDesc.View);
    Require(vm.ActiveAuxiliaryView == auxDesc.View, $"ActiveAuxiliaryView mismatch for {auxDesc.Id}");
    Require(vm.FocusTargetAutomationId == auxDesc.AutomationId,
        $"Opening '{auxDesc.Id}' must move focus target to '{auxDesc.AutomationId}', got '{vm.FocusTargetAutomationId}'");
    Require(vm.DismissActiveOverlay(), $"Escape dismissal must dismiss auxiliary dialog '{auxDesc.Id}'");
    Require(vm.ActiveAuxiliaryView is null, $"ActiveAuxiliaryView must be null after Escape on '{auxDesc.Id}'");
    Require(vm.FocusTargetAutomationId == "editor.body",
        $"Escape dismissal of '{auxDesc.Id}' must restore focus to 'editor.body', got '{vm.FocusTargetAutomationId}'");
}
Require(vm.OpenCommandPalette() && vm.IsCommandPaletteOpen && vm.FocusTargetAutomationId == "pane.searchBox",
    "OpenCommandPalette must open palette and focus pane.searchBox");
Require(vm.DismissActiveOverlay() && !vm.IsCommandPaletteOpen && vm.FocusTargetAutomationId == "editor.body",
    "Escape dismissal must close command palette and restore focus to editor.body");
Require(vm.SetFocusMode(true).IsOk && vm.IsFocusMode, "SetFocusMode(true) failed before Escape check");
Require(vm.DismissActiveOverlay() && !vm.IsFocusMode && vm.FocusTargetAutomationId == "editor.body",
    "Escape dismissal must exit Focus Mode when no modal or palette is open");
Require(!vm.DismissActiveOverlay(), "DismissActiveOverlay must return false when nothing is open");

// 7. Vim mode (`vim.feed` & `vim.reset`)
BrulionRpcResponse vimFeed = vm.Vim.Feed("Pierwsza linia\nDruga żółta linia\nTrzecia", "jdd");
Require(vimFeed.IsOk, $"vim.feed jdd failed: {vimFeed}");
using (JsonDocument vimDoc = JsonDocument.Parse(vimFeed.Json))
{
    string[] lines = vimDoc.RootElement.GetProperty("lines").EnumerateArray().Select(e => e.GetString() ?? "").ToArray();
    string reg = vimDoc.RootElement.GetProperty("register").GetString() ?? "";
    Require(
        lines.Length == 2 && lines[0] == "Pierwsza linia" && lines[1] == "Trzecia" && reg == "Druga żółta linia",
        $"vim.feed jdd produced unexpected state: {vimFeed.Json}");
}
BrulionRpcResponse vimReset = vm.Vim.Reset("Start");
Require(vimReset.IsOk, $"vim.reset failed: {vimReset}");

// 8. EN / PL / DE i18n including exact Polish CLDR plurals + SetLocale
Require(BrulionNative.I18nTranslate("pl", "count.tasks", 1UL) == "1 zadanie", "PL singular mismatch");
Require(BrulionNative.I18nTranslate("pl", "count.tasks", 2UL) == "2 zadania", "PL few (2) mismatch");
Require(BrulionNative.I18nTranslate("pl", "count.tasks", 5UL) == "5 zadań", "PL many (5) mismatch");
Require(BrulionNative.I18nTranslate("pl", "count.tasks", 12UL) == "12 zadań", "PL teen (12) mismatch");
Require(BrulionNative.I18nTranslate("pl", "count.tasks", 23UL) == "23 zadania", "PL few (23) mismatch");
Require(BrulionNative.I18nTranslate("en", "count.tasks", 1UL) == "1 task", "EN singular mismatch");
Require(BrulionNative.I18nTranslate("en", "count.tasks", 5UL) == "5 tasks", "EN plural mismatch");
Require(BrulionNative.I18nTranslate("de", "count.tasks", 1UL) == "1 Aufgabe", "DE singular mismatch");
Require(BrulionNative.I18nTranslate("de", "count.tasks", 5UL) == "5 Aufgaben", "DE plural mismatch");

Require(vm.SetLocale("pl").IsOk && vm.GetDestinationLabel(BrulionDestinationKind.Journal) == "Dziennik", "PL SetLocale failed");
Require(vm.GetDestinationAutomationName(BrulionDestinationKind.Gym) == "Siłownia — widok", "PL UIA destination name mismatch");
Require(vm.GetAuxiliaryAutomationName(BrulionAuxiliaryView.BackupsView) == "Okno kopii zapasowych", "PL UIA aux name mismatch");
Require(vm.GetSettingsSectionAutomationName(BrulionSettingsSectionId.Security) == "Ustawienia: Bezpieczeństwo", "PL UIA settings name mismatch");
Require(vm.GetControlAutomationName("action.save") == "Zapisz aktywną notatkę", "PL UIA save button name mismatch");
Require(
    vm.CryptoTcbBannerText.Contains("kryptografii", StringComparison.OrdinalIgnoreCase)
        || vm.CryptoTcbBannerText.Contains("Szyfrowanie", StringComparison.Ordinal),
    $"PL CryptoTcbBannerText not localized: '{vm.CryptoTcbBannerText}'");
Require(vm.LiveAnnouncementText.Contains("Polski", StringComparison.Ordinal), $"PL locale live announcement missing: '{vm.LiveAnnouncementText}'");

Require(vm.SetLocale("de").IsOk && vm.GetDestinationLabel(BrulionDestinationKind.Journal) == "Tagebuch", "DE SetLocale failed");
Require(vm.GetDestinationAutomationName(BrulionDestinationKind.Flashcards) == "Lernkarten — Ansicht", "DE UIA destination name mismatch");
Require(vm.GetAuxiliaryAutomationName(BrulionAuxiliaryView.DrawingBoard) == "Zeichenbrett-Dialog", "DE UIA aux name mismatch");
Require(vm.GetSettingsSectionAutomationName(BrulionSettingsSectionId.Appearance) == "Einstellungen: Aussehen", "DE UIA settings name mismatch");
Require(vm.GetControlAutomationName("action.save") == "Aktive Notiz speichern", "DE UIA save button name mismatch");
Require(vm.CryptoTcbBannerText.Contains("Krypto", StringComparison.Ordinal) || vm.CryptoTcbBannerText.Contains("Rust-FFI", StringComparison.Ordinal),
    $"DE CryptoTcbBannerText not localized: '{vm.CryptoTcbBannerText}'");

Require(vm.SetLocale("en").IsOk && vm.GetDestinationLabel(BrulionDestinationKind.Journal) == "Journal", "EN SetLocale failed");
Require(vm.GetControlAutomationName("action.save") == "Save active note", "EN UIA save button name mismatch");

// 9. Theme tokens (Nocny 2 <-> Papier 2), Close-to-tray & Focus Mode
Require(vm.SurfaceBackgroundHex == BrulionThemeTokens.Nocny2Bg && vm.AccentHex == BrulionThemeTokens.Nocny2Accent, "Default theme must be Nocny 2");
vm.IsDarkTheme = false;
Require(vm.SurfaceBackgroundHex == BrulionThemeTokens.Papier2Bg && vm.AccentHex == BrulionThemeTokens.Papier2Accent && vm.ThemeName == "Papier 2", "Light theme must be Papier 2");
Require(vm.LiveAnnouncementText.Contains("Papier 2", StringComparison.Ordinal), $"Theme switch must emit live announcement: '{vm.LiveAnnouncementText}'");
vm.IsDarkTheme = true;
Require(vm.SetCloseToTray(true).IsOk && vm.CloseToTray, "SetCloseToTray(true) failed");
Require(vm.SetCloseToTray(false).IsOk && !vm.CloseToTray, "SetCloseToTray(false) failed");
Require(vm.SetFocusMode(true).IsOk && vm.IsFocusMode, "SetFocusMode(true) failed");
Require(vm.UiStateJson().Contains("\"focus_mode\":true", StringComparison.Ordinal), "UiState missing focus_mode:true");
Require(vm.ToggleFocusMode().IsOk && !vm.IsFocusMode, "ToggleFocusMode() did not turn off Focus Mode");

// 10. HostCallRaw native CRUD + fail-closed host_tls_required & host_runtime_required
using var n3 = BrulionSession.OpenMemory(BrulionPlatform.Windows);
var n3Coord = new BrulionTrayAndQuitCoordinator(n3);
var n3Settings = new BrulionSettingsDomainViewModel(n3);
var n3Agents = new BrulionAgentStreamViewModel(n3);

BrulionRpcResponse syncSave = n3Settings.SaveSyncConfig("{\"enabled\":true,\"provider\":\"syncthing\",\"label\":\"Łódź\"}");
Require(syncSave.IsOk, $"sync_save_config failed: {syncSave}");
BrulionRpcResponse syncGet = n3Settings.GetSyncConfig();
Require(syncGet.IsOk && syncGet.Json.Contains("syncthing", StringComparison.Ordinal) && syncGet.Json.Contains("Łódź", StringComparison.Ordinal), $"sync_get_config lost data: {syncGet}");

BrulionRpcResponse ghSync = n3Settings.SyncGithubNow();
Require(ghSync.RequiresHostTls, $"github_sync_now must fail closed with host_tls_required: {ghSync}");

BrulionRpcResponse ptyTerm = n3Settings.ExecuteCodeTerminal("echo hi");
Require(ptyTerm.RequiresHostRuntime && ptyTerm.Json.Contains("host_process_runtime_required", StringComparison.Ordinal), $"code_terminal_exec must fail closed with host_process_runtime_required: {ptyTerm}");

// 11. UI orchestration: multi-window window_hold isolation, release, quit guard
Require(n3Coord.HoldWindow("main", "source", "Łódź.md").IsOk, "window_hold main failed");
Require(n3Coord.HoldWindow("note-2", "source", "Gdańsk.md").IsOk, "window_hold note-2 failed");
Require(n3Coord.WindowHoldCount == 2UL, $"Expected 2 held windows, got {n3Coord.WindowHoldCount}");

BrulionRpcResponse closeMainPrompt = n3Coord.RequestWindowClose("main", forceDiscard: false);
Require(closeMainPrompt.IsOk && closeMainPrompt.Json.Contains("NeedsConfirmation", StringComparison.Ordinal) && closeMainPrompt.Json.Contains("Łódź.md", StringComparison.Ordinal), $"main close must require confirmation: {closeMainPrompt}");

// Force-discarding `main` MUST preserve `note-2`'s hold!
BrulionRpcResponse closeMainForce = n3Coord.RequestWindowClose("main", forceDiscard: true);
Require(closeMainForce.IsOk && closeMainForce.Json.Contains("Allowed", StringComparison.Ordinal), $"force close main failed: {closeMainForce}");
Require(n3Coord.WindowHoldCount == 1UL, $"Expected note-2 still held after force-closing main, got {n3Coord.WindowHoldCount}");
BrulionRpcResponse closeNote2 = n3Coord.RequestWindowClose("note-2", forceDiscard: false);
Require(closeNote2.IsOk && closeNote2.Json.Contains("Gdańsk.md", StringComparison.Ordinal), $"note-2 hold was clobbered: {closeNote2}");
Require(n3Coord.ReleaseWindow("note-2").IsOk && n3Coord.WindowHoldCount == 0UL, "window_release note-2 failed");

// 12. Agent streaming + lossless FIFO prompt queue
BrulionRpcResponse st1 = n3Agents.StartOrQueue("thr-win", "Pierwsze pytanie");
Require(st1.IsOk && st1.Json.Contains("Starting", StringComparison.Ordinal), $"agent_stream_start failed: {st1}");
BrulionRpcResponse sd1 = n3Agents.AppendDelta("thr-win", "Odpowiedź żółwia ");
Require(sd1.IsOk && sd1.Json.Contains("Streaming", StringComparison.Ordinal) && sd1.Json.Contains("żółwia", StringComparison.Ordinal), $"agent_stream_delta failed: {sd1}");
BrulionRpcResponse sq2 = n3Agents.StartOrQueue("thr-win", "Drugie FIFO");
Require(sq2.IsOk && sq2.Json.Contains("Drugie FIFO", StringComparison.Ordinal), $"FIFO queue prompt 2 failed: {sq2}");
BrulionRpcResponse sq3 = n3Agents.Enqueue("thr-win", "Trzecie FIFO");
Require(sq3.IsOk && sq3.Json.Contains("Trzecie FIFO", StringComparison.Ordinal), $"FIFO queue prompt 3 failed: {sq3}");
BrulionRpcResponse sp1 = n3Agents.SetPermission("thr-win", "perm-1", "Run dotnet test", resolved: false);
Require(sp1.IsOk && sp1.Json.Contains("AwaitingPermission", StringComparison.Ordinal), $"permission await failed: {sp1}");
BrulionRpcResponse sp2 = n3Agents.SetPermission("thr-win", "perm-1", "", resolved: true);
Require(sp2.IsOk && sp2.Json.Contains("Streaming", StringComparison.Ordinal), $"permission resolve failed: {sp2}");
BrulionRpcResponse sf1 = n3Agents.FinishTurn("thr-win");
Require(sf1.IsOk, $"finish_turn #1 failed: {sf1}");
using (JsonDocument d1 = JsonDocument.Parse(sf1.ExtractResultJson() ?? "{}"))
{
    Require(
        d1.RootElement.GetProperty("active_prompt").GetString() == "Drugie FIFO"
            && d1.RootElement.GetProperty("phase").GetString() == "Starting",
        $"finish_turn must promote 'Drugie FIFO' first: {sf1}");
}
BrulionRpcResponse sf2 = n3Agents.FinishTurn("thr-win");
Require(sf2.IsOk, $"finish_turn #2 failed: {sf2}");
using (JsonDocument d2 = JsonDocument.Parse(sf2.ExtractResultJson() ?? "{}"))
{
    Require(
        d2.RootElement.GetProperty("active_prompt").GetString() == "Trzecie FIFO"
            && d2.RootElement.GetProperty("phase").GetString() == "Starting",
        $"finish_turn must promote 'Trzecie FIFO' second: {sf2}");
}
BrulionRpcResponse sf3 = n3Agents.FinishTurn("thr-win");
Require(sf3.IsOk, $"finish_turn #3 failed: {sf3}");
using (JsonDocument d3 = JsonDocument.Parse(sf3.ExtractResultJson() ?? "{}"))
{
    Require(
        d3.RootElement.GetProperty("phase").GetString() == "Idle"
            && d3.RootElement.GetProperty("active_prompt").GetString() == "",
        $"finish_turn must return to Idle once queue is empty: {sf3}");
}

// 13. Reminders locked-app redaction + Tray recent-notes hiding under App Lock
const string remindersJson = "[{\"id\":\"rem-1\",\"source\":\"vault\",\"title\":\"Tajne spotkanie Łódź\",\"body\":\"Kod 9876\",\"due_epoch_sec\":100,\"snoozed_until_sec\":0,\"dismissed\":false,\"redacted\":false}]";
Require(n3Coord.ReconcileReminders(remindersJson).IsOk, "reminders_reconcile failed");

BrulionRpcResponse remUnlocked = n3Coord.GetNextDueReminder(200);
Require(remUnlocked.IsOk && remUnlocked.Json.Contains("Tajne spotkanie Łódź", StringComparison.Ordinal) && !BrulionTrayAndQuitCoordinator.IsReminderResponseRedacted(remUnlocked), $"Unlocked reminder must expose title: {remUnlocked}");

IReadOnlyList<string> recentTitles = ["Poufny budżet.md", "Plan Łodzi.md"];
IReadOnlyList<BrulionTrayMenuItem> trayUnlocked = n3Coord.BuildTrayRecentNotesMenu(recentTitles, "pl");
Require(trayUnlocked.Count == 2 && trayUnlocked.All(i => !i.IsRedacted) && trayUnlocked[0].Label == "Poufny budżet.md", "Unlocked tray menu must show recent note titles");

Require(n3Coord.LockApp().IsOk && n3Coord.IsAppLocked, "lock_app failed");
BrulionRpcResponse remLocked = n3Coord.GetNextDueReminder(200);
Require(remLocked.IsOk && BrulionTrayAndQuitCoordinator.IsReminderResponseRedacted(remLocked) && !remLocked.Json.Contains("Tajne spotkanie", StringComparison.Ordinal) && !remLocked.Json.Contains("9876", StringComparison.Ordinal), $"Locked reminder leaked secret text: {remLocked}");

IReadOnlyList<BrulionTrayMenuItem> trayLocked = n3Coord.BuildTrayRecentNotesMenu(recentTitles, "pl");
Require(trayLocked.Count == 1 && trayLocked[0].IsRedacted && trayLocked.All(i => !i.Label.Contains("Poufny", StringComparison.Ordinal) && !i.Label.Contains("Łodzi", StringComparison.Ordinal)), "Locked tray menu must hide recent note titles");

Require(n3Coord.UnlockApp().IsOk && !n3Coord.IsAppLocked, "unlock_app failed");
Require(n3Coord.SnoozeReminder("rem-1", 500).IsOk, "reminders_snooze failed");
BrulionRpcResponse remSnoozed = n3Coord.GetNextDueReminder(250);
Require(remSnoozed.IsOk && remSnoozed.ExtractResultJson() == "null", $"Snoozed reminder should not be due at 250: {remSnoozed}");
Require(n3Coord.DismissReminder("rem-1").IsOk, "reminders_dismiss failed");
BrulionRpcResponse remDismissed = n3Coord.GetNextDueReminder(900);
Require(remDismissed.IsOk && remDismissed.ExtractResultJson() == "null", $"Dismissed reminder should not be due at 900: {remDismissed}");

// 14. Real disk-backed vault persistence across session close & reopen (`BrulionSession.OpenDisk`)
string tempRoot = Path.Combine(Path.GetTempPath(), $"brulion-winui3-disk-{Guid.NewGuid():N}");
try
{
    string cfgDir = Path.Combine(tempRoot, "config");
    string dataDir = Path.Combine(tempRoot, "data");
    string vaultDir = Path.Combine(tempRoot, "sejf-łódź");
    Directory.CreateDirectory(cfgDir);
    Directory.CreateDirectory(dataDir);
    Directory.CreateDirectory(vaultDir);

    // Blood's `brulion_vault.is_confined_to` contract requires forward-slash root paths (rejects '\\').
    string cfgDirAbi = cfgDir.Replace('\\', '/');
    string dataDirAbi = dataDir.Replace('\\', '/');
    string vaultDirAbi = vaultDir.Replace('\\', '/');

    const string diskNotePath = "Projekty/Trwałość-Łódź.md";
    const string diskNoteBody = "# Trwałość dyskowa\nZażółć gęślą jaźń ąćęłńóśźż\n- [ ] Sprawdzić ponowne otwarcie\n";

    using (BrulionSession disk1 = BrulionSession.OpenDisk(cfgDirAbi, dataDirAbi, BrulionPlatform.Windows))
    {
        string dvc = disk1.Rpc("vault.create", $"{{\"path\":\"{BrulionViewModel.EscapeJson(vaultDirAbi)}\"}}");
        Require(dvc.Contains("\"open\":true", StringComparison.Ordinal), $"Disk vault.create failed: {dvc}");
        string dpc = disk1.Rpc(
            "page.create",
            $"{{\"path\":\"{BrulionViewModel.EscapeJson(diskNotePath)}\",\"content\":\"{BrulionViewModel.EscapeJson(diskNoteBody)}\"}}");
        Require(dpc.Contains("Trwałość-Łódź.md", StringComparison.Ordinal), $"Disk page.create failed: {dpc}");
        Require(disk1.PersistenceRev() >= 1UL, "Disk persistence rev must advance after write");
    }

    using (BrulionSession disk2 = BrulionSession.OpenDisk(cfgDirAbi, dataDirAbi, BrulionPlatform.Windows))
    {
        string dvo = disk2.Rpc("vault.open", $"{{\"path\":\"{BrulionViewModel.EscapeJson(vaultDirAbi)}\"}}");
        Require(dvo.Contains("\"open\":true", StringComparison.Ordinal), $"Disk vault.open on reopen failed: {dvo}");
        string dRead = disk2.Rpc("page.read", $"{{\"pageId\":\"{BrulionViewModel.EscapeJson(diskNotePath)}\"}}");
        Require(dRead.Contains("Zażółć gęślą jaźń ąćęłńóśźż", StringComparison.Ordinal), $"Disk reopen lost Polish UTF-8: {dRead}");
        string dSearch = disk2.Rpc("search.query", "{\"query\":\"ponowne\"}");
        Require(dSearch.Contains("Trwałość-Łódź.md", StringComparison.Ordinal), $"Disk reopen search missed note: {dSearch}");
    }

    // 14b. Full Desktop Parity Flow on disk via BrulionViewModel.CreateDisk:
    //      rename + incoming wikilink rewrite, move, orphan-protected trash & restore,
    //      tasks includeDone filtering, calendar dated Polish events, templates lifecycle,
    //      backup create & restore, local folder sync, and disk reopen verification.
    string parityVault = Path.Combine(tempRoot, "parity-sejf-łódź");
    string paritySyncDir = Path.Combine(tempRoot, "parity-sync-remote");
    Directory.CreateDirectory(parityVault);
    Directory.CreateDirectory(paritySyncDir);

    string backupIdToRestore = "";
    using (BrulionViewModel dvm1 = BrulionViewModel.CreateDisk(cfgDir, dataDir, BrulionPlatform.Windows))
    {
        _ = dvm1.CreateVault(parityVault);

        // Windows backslash path with Polish UTF-8 filename
        _ = dvm1.CreatePage("Projekty\\Żółć i gęś.md", "# Żółć i gęś\nTreść źródłowa: ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ\n");
        _ = dvm1.CreatePage("Indeks_Linków.md", "# Indeks\nOdniesienie: [[Projekty/Żółć i gęś]]\n");
        _ = dvm1.CreatePage("Dziennik_Kopia.md", "# Dziennik Kopia\nOryginalna treść przed kopią zapasową\n");

        // Snapshot backup before mutating Dziennik_Kopia.md
        BrulionRpcResponse parityBkp = dvm1.Auxiliary.CreateBackup();
        Require(parityBkp.IsOk, $"Parity backups.create failed: {parityBkp}");
        using (JsonDocument bDoc = JsonDocument.Parse(parityBkp.Json))
        {
            if (bDoc.RootElement.TryGetProperty("id", out JsonElement idEl))
            {
                backupIdToRestore = idEl.GetString() ?? "";
            }
            else if (bDoc.RootElement.TryGetProperty("backup_id", out JsonElement bidEl))
            {
                backupIdToRestore = bidEl.GetString() ?? "";
            }
        }
        Require(!string.IsNullOrEmpty(backupIdToRestore), $"backups.create did not return backup id: {parityBkp.Json}");

        // Rename with incoming wikilink rewrite
        BrulionRpcResponse ren = dvm1.RenamePage("Projekty\\Żółć i gęś.md", "Projekty\\Przemianowana_Żółć.md");
        Require(ren.IsOk, $"RenamePage failed: {ren}");
        string idxAfterRen = dvm1.ReadPage("Indeks_Linków.md");
        Require(idxAfterRen.Contains("Przemianowana_Żółć", StringComparison.Ordinal),
            $"RenamePage did not rewrite wikilink in Indeks_Linków.md: {idxAfterRen}");

        // Move into Archiwum
        BrulionRpcResponse mov = dvm1.MovePage("Projekty\\Przemianowana_Żółć.md", "Archiwum");
        Require(mov.IsOk, $"MovePage to Archiwum failed: {mov}");
        string movedRead = dvm1.ReadPage("Archiwum/Przemianowana_Żółć.md");
        Require(movedRead.Contains("ąćęłńóśźż", StringComparison.Ordinal),
            $"Moved note missing Polish UTF-8 content: {movedRead}");

        // Linked note must be refused by orphan cleanup.trash
        BrulionRpcResponse linkedTrash = dvm1.TrashPage("Archiwum/Przemianowana_Żółć.md");
        Require(!linkedTrash.IsOk, $"TrashPage must refuse linked note with incoming wikilinks: {linkedTrash}");

        // Trash and restore an unlinked Polish orphan note
        _ = dvm1.CreatePage("Archiwum\\Do_Kosza_Żółć.md", "# Do kosza\nPrzywracana treść: zażółć gęślą jaźń\n");
        BrulionRpcResponse orphanTrash = dvm1.TrashPage("Archiwum\\Do_Kosza_Żółć.md");
        Require(orphanTrash.IsOk, $"TrashPage on unlinked Polish orphan failed: {orphanTrash}");
        string trashEntryId = "";
        using (JsonDocument trDoc = JsonDocument.Parse(orphanTrash.Json))
        {
            if (trDoc.RootElement.TryGetProperty("entry_id", out JsonElement eidEl))
            {
                trashEntryId = eidEl.GetString() ?? "";
            }
            else if (trDoc.RootElement.TryGetProperty("entryId", out JsonElement eid2El))
            {
                trashEntryId = eid2El.GetString() ?? "";
            }
        }
        Require(!string.IsNullOrEmpty(trashEntryId), $"cleanup.trash did not return entry_id: {orphanTrash.Json}");
        BrulionRpcResponse trashList = dvm1.ListTrash();
        Require(trashList.IsOk && trashList.Json.Contains(trashEntryId, StringComparison.Ordinal),
            $"trash.list missing trashed entry: {trashList}");
        BrulionRpcResponse trashRestore = dvm1.RestoreTrash(trashEntryId);
        Require(trashRestore.IsOk, $"trash.restore failed: {trashRestore}");

        // Tasks includeDone:false vs includeDone:true + Calendar dated Polish event
        _ = dvm1.CreatePage(
            "Plan_Zadań.md",
            "# Plan\n- [ ] Otwarte zadanie żółć 📅 2026-12-29\n- [x] Zakończone zadanie łódź\n");
        BrulionRpcResponse openOnlyTasks = dvm1.ListTasks(includeDone: false);
        Require(
            openOnlyTasks.IsOk
                && openOnlyTasks.Json.Contains("Otwarte zadanie żółć", StringComparison.Ordinal)
                && !openOnlyTasks.Json.Contains("Zakończone zadanie łódź", StringComparison.Ordinal),
            $"tasks.list includeDone:false filtering mismatch: {openOnlyTasks}");
        BrulionRpcResponse allTasks = dvm1.ListTasks(includeDone: true);
        Require(
            allTasks.IsOk
                && allTasks.Json.Contains("Otwarte zadanie żółć", StringComparison.Ordinal)
                && allTasks.Json.Contains("Zakończone zadanie łódź", StringComparison.Ordinal),
            $"tasks.list includeDone:true missing tasks: {allTasks}");
        BrulionRpcResponse calRange = dvm1.Domain.OpenCalendarRange("2026-12-01", "2026-12-31");
        Require(calRange.IsOk && calRange.Json.Contains("2026-12-29", StringComparison.Ordinal),
            $"calendar.range missing 2026-12-29 dated Polish event: {calRange}");

        // Templates: saveFromPage -> list -> createPage -> insert
        _ = dvm1.CreatePage("Wzór_Notatki.md", "# {{title}}\nSzablon polski: ąćęłńóśźż\n");
        BrulionRpcResponse tplSave = dvm1.SaveTemplateFromPage("Wzór_Notatki.md", "Spotkanie_Żółć");
        Require(tplSave.IsOk, $"templates.saveFromPage failed: {tplSave}");
        BrulionRpcResponse tplList = dvm1.ListTemplates();
        Require(tplList.IsOk && tplList.Json.Contains("Spotkanie_Żółć", StringComparison.Ordinal),
            $"templates.list missing Polish template: {tplList}");
        BrulionRpcResponse tplCreate = dvm1.CreatePageFromTemplate(
            "Templates\\Spotkanie_Żółć.md",
            "Notatka_Z_Szablonu.md",
            "Narada Łódź");
        Require(tplCreate.IsOk, $"templates.createPage failed: {tplCreate}");
        string tplRead = dvm1.ReadPage("Notatka_Z_Szablonu.md");
        Require(
            tplRead.Contains("Narada Łódź", StringComparison.Ordinal)
                && tplRead.Contains("ąćęłńóśźż", StringComparison.Ordinal),
            $"templates.createPage did not expand Polish title/body: {tplRead}");
        BrulionRpcResponse tplInsert = dvm1.InsertTemplate("Templates/Spotkanie_Żółć.md", "Wstawka Żółć");
        Require(tplInsert.IsOk && tplInsert.Json.Contains("Wstawka Żółć", StringComparison.Ordinal),
            $"templates.insert failed: {tplInsert}");

        // Backup restore round-trip (tested after verifying rename/move/restore persistence across disk reopen below)
        // Local folder sync round-trip
        BrulionRpcResponse syncSt = dvm1.GetLocalSyncStatus(paritySyncDir);
        Require(syncSt.IsOk, $"sync.status local folder failed: {syncSt}");
        BrulionRpcResponse syncTrig = dvm1.TriggerLocalSync(paritySyncDir);
        Require(syncTrig.IsOk, $"sync.trigger local folder failed: {syncTrig}");
    }

    // Reopen from disk completely fresh and confirm rename + move + wikilink + restore + template persisted
    using (BrulionViewModel dvm2 = BrulionViewModel.CreateDisk(cfgDir, dataDir, BrulionPlatform.Windows))
    {
        _ = dvm2.OpenVault(parityVault);
        string rMoved = dvm2.ReadPage("Archiwum/Przemianowana_Żółć.md");
        Require(rMoved.Contains("Treść źródłowa: ąćęłńóśźż", StringComparison.Ordinal),
            $"Renamed+moved note did not survive disk close & reopen: {rMoved}");
        string rRestored = dvm2.ReadPage("Archiwum/Do_Kosza_Żółć.md");
        Require(rRestored.Contains("Przywracana treść: zażółć gęślą jaźń", StringComparison.Ordinal),
            $"Restored orphan note did not survive disk close & reopen: {rRestored}");
        string rLinks = dvm2.ReadPage("Indeks_Linków.md");
        Require(rLinks.Contains("Przemianowana_Żółć", StringComparison.Ordinal),
            $"Rewritten wikilink did not survive disk close & reopen: {rLinks}");
        string rTpl = dvm2.ReadPage("Notatka_Z_Szablonu.md");
        Require(rTpl.Contains("Narada Łódź", StringComparison.Ordinal),
            $"Template-created note did not survive disk close & reopen: {rTpl}");
        string rSearch = dvm2.Search("zażółć");
        Require(rSearch.Contains("Do_Kosza_Żółć.md", StringComparison.Ordinal),
            $"Search with Polish diacritics after disk reopen missed restored note: {rSearch}");

        // Now verify backup restore round-trip rolls back overwritten Dziennik_Kopia.md cleanly
        _ = dvm2.ReadPage("Dziennik_Kopia.md");
        dvm2.EditorContent = "# OVERWRITTEN_BEFORE_RESTORE\n";
        _ = dvm2.SaveActivePage();
        BrulionRpcResponse bkpRestore = dvm2.Auxiliary.RestoreBackup(backupIdToRestore);
        Require(bkpRestore.IsOk, $"backups.restore failed: {bkpRestore}");
        string restoredBkpRead = dvm2.ReadPage("Dziennik_Kopia.md");
        Require(
            !restoredBkpRead.Contains("OVERWRITTEN_BEFORE_RESTORE", StringComparison.Ordinal)
                && restoredBkpRead.Contains("Oryginalna treść przed kopią zapasową", StringComparison.Ordinal),
            $"backups.restore did not restore original note content: {restoredBkpRead}");
    }
}
finally
{
    if (Directory.Exists(tempRoot))
    {
        Directory.Delete(tempRoot, recursive: true);
    }
}

// 15. Fail-closed Rust Crypto TCB verification on raw Blood (including ViewModel App Lock & E2EE methods)
BrulionRpcResponse enc = vm.CallRawRpc("encryption.status", "{}");
BrulionRpcResponse lck = vm.CallRawRpc("lock.status", "{}");
Require(enc.IsDelegatedToRustFfi, $"encryption.status must fail closed with delegate_rust_ffi: {enc}");
Require(lck.IsDelegatedToRustFfi, $"lock.status must fail closed with delegate_rust_ffi: {lck}");
Require(vm.VerifyCryptoTcb() && vm.CryptoTcbVerified, "VerifyCryptoTcb() must pass for encryption.* & lock.*");

const string standaloneSecretPin = "591827";
const string standaloneSecretPw = "TajneHasłoStandalone!9";
Require(vm.ConfigureAppLock(standaloneSecretPin).IsDelegatedToRustFfi, "Standalone ConfigureAppLock must fail closed");
Require(!vm.AppLockAnnouncement.Contains(standaloneSecretPin, StringComparison.Ordinal)
    && !vm.AppLockErrorText.Contains(standaloneSecretPin, StringComparison.Ordinal),
    "Standalone ConfigureAppLock must never echo PIN");
Require(vm.LockApp().IsDelegatedToRustFfi && !vm.IsAppLocked, "Standalone LockApp must fail closed without locking");
Require(vm.UnlockApp(standaloneSecretPin).IsDelegatedToRustFfi, "Standalone UnlockApp must fail closed");
Require(!vm.AppLockAnnouncement.Contains(standaloneSecretPin, StringComparison.Ordinal),
    "Standalone UnlockApp must never echo PIN");
Require(vm.EncryptNote(polishNotePath, standaloneSecretPw).IsDelegatedToRustFfi, "Standalone EncryptNote must fail closed");
Require(!vm.LiveAnnouncementText.Contains(standaloneSecretPw, StringComparison.Ordinal),
    "Standalone EncryptNote must never echo password");
Require(vm.LockNote(polishNotePath).IsDelegatedToRustFfi, "Standalone LockNote must fail closed");
Require(vm.UnlockNote(polishNotePath, standaloneSecretPw).IsDelegatedToRustFfi, "Standalone UnlockNote must fail closed");
Require(vm.DecryptNotePermanently(polishNotePath, standaloneSecretPw).IsDelegatedToRustFfi, "Standalone DecryptNotePermanently must fail closed");

// 16. BrulionHybridRouter classification, unattached fail-closed routing, and live Rust FFI round-trip
Require(BrulionHybridRouter.CanonicalCryptoMethods.Count == 12, "Expected 12 canonical crypto RPC methods");
foreach (string cryptoMethod in BrulionHybridRouter.CanonicalCryptoMethods)
{
    Require(BrulionHybridRouter.IsRustCryptoMethod(cryptoMethod), $"Crypto method not classified for Rust: {cryptoMethod}");
    Require(BrulionHybridRouter.IsRustCryptoMethod($"  {cryptoMethod}  "), $"Whitespace-padded crypto method not classified: {cryptoMethod}");
    Require(BrulionHybridRouter.IsRustCryptoMethod(cryptoMethod.ToUpperInvariant()), $"Uppercase crypto method not classified: {cryptoMethod}");
}
Require(BrulionHybridRouter.IsRustCryptoMethod("encryption.futureKeyRotation"), "Future encryption.* method must classify as Rust-routed");
Require(BrulionHybridRouter.IsRustCryptoMethod("lock.futureBiometric"), "Future lock.* method must classify as Rust-routed");
Require(!BrulionHybridRouter.IsRustCryptoMethod("page.read"), "page.read must not classify as crypto");
Require(!BrulionHybridRouter.IsRustCryptoMethod("encryptionHelper.foo"), "encryptionHelper.foo must not classify as crypto");
Require(!BrulionHybridRouter.IsRustCryptoMethod("locking.bar"), "locking.bar must not classify as crypto");
Require(!BrulionHybridRouter.IsRustCryptoMethod(""), "empty method must not classify as crypto");

// Unattached fail-closed router must NEVER touch Blood (proven with a disposed Blood session!).
using BrulionSession disposedBlood = BrulionSession.OpenMemory(BrulionPlatform.Windows);
disposedBlood.Dispose();
using (BrulionHybridRouter unattached = BrulionHybridRouter.CreateFailClosed())
{
    Require(
        !unattached.IsRustFfiLoaded && !unattached.IsHostEffectAttached && unattached.RustAbiVersion is null,
        "Unattached router must report not loaded");
    foreach (string cryptoMethod in BrulionHybridRouter.CanonicalCryptoMethods)
    {
        BrulionHybridRpcResult res = unattached.CallRpc(disposedBlood, cryptoMethod, "{}");
        Require(res.Route == BrulionHybridRoute.FailClosedRustFfi, $"Unattached router misrouted {cryptoMethod}: {res.Route}");
        Require(res.Response.IsDelegatedToRustFfi, $"Unattached router must fail closed with delegate_rust_ffi for {cryptoMethod}: {res.Response}");
    }
    foreach (string effectKind in BrulionHybridRouter.CanonicalHostEffectKinds)
    {
        BrulionHybridRpcResult heRes = unattached.CallHostEffect(effectKind, "{}");
        Require(
            heRes.Route == BrulionHybridRoute.FailClosedRustFfi,
            $"Unattached router misrouted host effect {effectKind}: {heRes.Route}");
        Require(
            heRes.Response.Status == BrulionStatus.RpcError && heRes.Response.ExtractErrorCode() == effectKind,
            $"Unattached router must fail closed with '{effectKind}': {heRes.Response}");
    }
    BrulionHybridRpcResult bloodRoute = unattached.CallRpc(n3, "app.bootstrap", "{}");
    Require(bloodRoute.Route == BrulionHybridRoute.Blood && bloodRoute.Response.IsOk, $"Non-crypto RPC must route to Blood: {bloodRoute}");
}

// Canonical HostEffect registry & classification checks
Require(BrulionHybridRouter.CanonicalHostEffectKinds.Count == 10, "Expected 10 canonical HostEffect kinds");
foreach (string effectKind in BrulionHybridRouter.CanonicalHostEffectKinds)
{
    Require(BrulionHybridRouter.IsCanonicalHostEffectKind(effectKind), $"HostEffect not classified: {effectKind}");
    Require(BrulionHybridRouter.IsCanonicalHostEffectKind($"  {effectKind}  "), $"Trimmed HostEffect not classified: {effectKind}");
}
Require(!BrulionHybridRouter.IsCanonicalHostEffectKind("unknown_host_effect"), "Unknown HostEffect must not classify as canonical");
Require(!BrulionHybridRouter.IsCanonicalHostEffectKind(""), "Empty HostEffect must not classify as canonical");

// Auto-discovery resolution precedence: explicit > BRULION_RUST_FFI_LIB > AppContext.BaseDirectory > null
string autoDiscoverDir = Path.Combine(Path.GetTempPath(), $"brulion-winui3-autodiscover-{Guid.NewGuid():N}");
try
{
    Directory.CreateDirectory(autoDiscoverDir);
    string dummyLib = Path.Combine(autoDiscoverDir, BrulionHybridRouter.DefaultRustFfiFileName);
    Require(
        BrulionHybridRouter.ResolveLibraryPath(null, null, autoDiscoverDir) is null,
        "Auto-discovery must return null when library is absent beside executable");
    File.WriteAllBytes(dummyLib, [0x00]);
    Require(
        BrulionHybridRouter.ResolveLibraryPath(null, null, autoDiscoverDir) == dummyLib,
        "Auto-discovery must find default Rust FFI library beside executable when env is unset");
    Require(
        BrulionHybridRouter.ResolveLibraryPath(null, "/env/override.so", autoDiscoverDir) == "/env/override.so",
        "BRULION_RUST_FFI_LIB must take precedence over auto-discovery");
    Require(
        BrulionHybridRouter.ResolveLibraryPath("/explicit/override.so", "/env/override.so", autoDiscoverDir) == "/explicit/override.so",
        "Explicit library path must take precedence over env and auto-discovery");
}
finally
{
    if (Directory.Exists(autoDiscoverDir))
    {
        Directory.Delete(autoDiscoverDir, recursive: true);
    }
}

// Non-existent library path must fail honestly and stay fail-closed.
using (BrulionHybridRouter badPathRouter = BrulionHybridRouter.TryOpenMemory(
    BrulionPlatform.Windows,
    "/nonexistent/brulion_platform_ffi_missing.so"))
{
    Require(!badPathRouter.IsRustFfiLoaded && !badPathRouter.IsHostEffectAttached, "Missing Rust library must not report loaded");
    Require(!string.IsNullOrWhiteSpace(badPathRouter.RustLoadError), "Missing Rust library must record honest RustLoadError");
    BrulionRpcResponse badCrypto = badPathRouter.RouteCryptoRpc("lock.status", "{}");
    Require(badCrypto.IsDelegatedToRustFfi, $"Missing Rust library must still fail closed: {badCrypto}");
    BrulionRpcResponse badEffect = badPathRouter.ExecuteHostEffect("host_sandbox_vm_required", "{}");
    Require(
        badEffect.Status == BrulionStatus.RpcError && badEffect.ExtractErrorCode() == "host_sandbox_vm_required",
        $"Missing Rust library must fail closed for host effect: {badEffect}");
}

// ViewModel optional hybrid integration (unattached fails closed without hitting Blood)
Require(!vm.IsRustHostEffectAttached, "Blood-only VM must report IsRustHostEffectAttached=false");
BrulionRpcResponse bloodOnlyEffect = vm.CallHostEffect("host_tls_required", "{}");
Require(
    bloodOnlyEffect.RequiresHostTls && vm.LastFailClosedNotice.Contains("host_tls_required", StringComparison.Ordinal),
    $"Blood-only VM CallHostEffect must fail closed and record notice: {bloodOnlyEffect} / '{vm.LastFailClosedNotice}'");

using (var hybridVmFailClosed = new BrulionViewModel(n3, BrulionHybridRouter.CreateFailClosed(), ownsRouter: true))
{
    Require(!hybridVmFailClosed.IsRustCryptoAttached && !hybridVmFailClosed.IsRustHostEffectAttached, "Fail-closed hybrid VM must report unattached");
    BrulionRpcResponse vmCrypto = hybridVmFailClosed.CallCryptoRpc("encryption.status", "{}");
    Require(vmCrypto.IsDelegatedToRustFfi, $"ViewModel.CallCryptoRpc must fail closed: {vmCrypto}");
    BrulionRpcResponse vmRawCrypto = hybridVmFailClosed.CallRawRpc("lock.status", "{}");
    Require(vmRawCrypto.IsDelegatedToRustFfi, $"ViewModel.CallRawRpc must fail closed for lock.status: {vmRawCrypto}");
    BrulionRpcResponse vmEffect = hybridVmFailClosed.CallHostEffect("host_sandbox_vm_required", "{}");
    Require(
        vmEffect.RequiresHostRuntime && vmEffect.ExtractErrorCode() == "host_sandbox_vm_required",
        $"ViewModel.CallHostEffect must fail closed: {vmEffect}");
}

// Live audited Rust FFI E2EE encrypt/lock/unlock + App Lock PIN + brulion_session_host_effect round-trip when BRULION_RUST_FFI_LIB is set
string? rustFfiEnv = Environment.GetEnvironmentVariable(BrulionHybridRouter.RustFfiEnvVar);
bool rustRoundTripVerified = false;
bool hostEffectRoundTripVerified = false;
if (!string.IsNullOrWhiteSpace(rustFfiEnv))
{
    using var rustRouter = BrulionHybridRouter.TryOpenMemory(BrulionPlatform.Windows, rustFfiEnv);
    Require(rustRouter.IsRustFfiLoaded, $"Failed to load {BrulionHybridRouter.RustFfiEnvVar}='{rustFfiEnv}': {rustRouter.RustLoadError}");
    Require(rustRouter.IsHostEffectAttached, "Loaded brulion_platform_ffi must attach brulion_session_host_effect");
    Require(rustRouter.RustAbiVersion == 1u, $"Expected Rust ABI version 1, got {rustRouter.RustAbiVersion}");

    foreach (string cryptoMethod in BrulionHybridRouter.CanonicalCryptoMethods)
    {
        BrulionHybridRpcResult res = rustRouter.CallRpc(n3, cryptoMethod, "{}");
        Require(res.Route == BrulionHybridRoute.RustCrypto, $"Loaded router must route {cryptoMethod} to RustCrypto, got {res.Route}");
        Require(!res.Response.IsDelegatedToRustFfi, $"Loaded Rust FFI must not return delegate_rust_ffi for {cryptoMethod}: {res.Response}");
    }

    // The 12-method loop above invoked `lock.lock` on the Rust session (no PIN configured yet);
    // unlock it explicitly before creating the vault for the E2EE round-trip.
    BrulionRpcResponse preUnlock = rustRouter.RouteCryptoRpc("lock.unlock", "{\"passphrase\":\"\"}");
    Require(preUnlock.IsOk, $"Rust pre-E2EE lock.unlock failed: {preUnlock}");

    // Bootstrap vault + Polish UTF-8 note in audited Rust session for full E2EE round-trip
    BrulionRpcResponse rv = rustRouter.CallRustSessionRaw(
        "vault.create",
        "{\"name\":\"rust-e2ee-łódź\",\"path\":\"/rust-e2ee-łódź\"}");
    Require(rv.IsOk, $"Rust vault.create failed: {rv}");
    const string secretBody = "# Sekret\nZażółć gęślą jaźń ąćęłńóśźż\n";
    BrulionRpcResponse rp = rustRouter.CallRustSessionRaw(
        "page.create",
        "{\"title\":\"Łódź-Sekret\",\"folderId\":\"Tajne\"}");
    Require(rp.IsOk, $"Rust page.create failed: {rp}");
    string secretPageId;
    using (JsonDocument rpDoc = JsonDocument.Parse(rp.Json))
    {
        secretPageId = rpDoc.RootElement.GetProperty("id").GetString() ?? "";
    }
    Require(!string.IsNullOrEmpty(secretPageId), $"Rust page.create returned empty id: {rp.Json}");
    BrulionRpcResponse rw = rustRouter.CallRustSessionRaw(
        "page.write",
        $"{{\"pageId\":\"{BrulionViewModel.EscapeJson(secretPageId)}\",\"content\":\"{BrulionViewModel.EscapeJson(secretBody)}\"}}");
    Require(rw.IsOk, $"Rust page.write failed: {rw}");

    BrulionRpcResponse encNote = rustRouter.RouteCryptoRpc(
        "encryption.encryptNote",
        $"{{\"pageId\":\"{BrulionViewModel.EscapeJson(secretPageId)}\",\"password\":\"HasłoŁódź!42\",\"hint\":\"miasto\"}}");
    Require(encNote.IsOk && encNote.Json.Contains(".mdenc", StringComparison.Ordinal), $"Rust encryption.encryptNote failed: {encNote}");
    string encPath;
    using (JsonDocument encDoc = JsonDocument.Parse(encNote.Json))
    {
        encPath = encDoc.RootElement.GetProperty("path").GetString() ?? "";
    }
    Require(encPath.EndsWith(".mdenc", StringComparison.Ordinal), $"Expected .mdenc path, got '{encPath}'");

    BrulionRpcResponse lockNote = rustRouter.RouteCryptoRpc(
        "encryption.lockNote",
        $"{{\"pageId\":\"{BrulionViewModel.EscapeJson(encPath)}\"}}");
    Require(lockNote.IsOk, $"Rust encryption.lockNote failed: {lockNote}");

    BrulionRpcResponse encStatusLocked = rustRouter.RouteCryptoRpc(
        "encryption.status",
        $"{{\"pageId\":\"{BrulionViewModel.EscapeJson(encPath)}\"}}");
    Require(
        encStatusLocked.IsOk
            && encStatusLocked.Json.Contains("\"isEncryptedNote\":true", StringComparison.Ordinal)
            && encStatusLocked.Json.Contains("\"isUnlocked\":false", StringComparison.Ordinal),
        $"Expected locked encrypted note status: {encStatusLocked}");

    BrulionRpcResponse wrongPw = rustRouter.RouteCryptoRpc(
        "encryption.unlockNote",
        $"{{\"pageId\":\"{BrulionViewModel.EscapeJson(encPath)}\",\"password\":\"złe-hasło\"}}");
    Require(
        !wrongPw.IsOk || wrongPw.Json.Contains("\"ok\":false", StringComparison.Ordinal),
        $"Wrong password must fail unlockNote: {wrongPw}");

    BrulionRpcResponse rightPw = rustRouter.RouteCryptoRpc(
        "encryption.unlockNote",
        $"{{\"pageId\":\"{BrulionViewModel.EscapeJson(encPath)}\",\"password\":\"HasłoŁódź!42\"}}");
    Require(
        rightPw.IsOk && rightPw.Json.Contains("Zażółć gęślą jaźń ąćęłńóśźż", StringComparison.Ordinal),
        $"Right password unlockNote lost Polish UTF-8: {rightPw}");

    // Complete .md -> .mdenc -> decryptNotePermanently -> .md round-trip
    BrulionRpcResponse permDec = rustRouter.RouteCryptoRpc(
        "encryption.decryptNotePermanently",
        $"{{\"pageId\":\"{BrulionViewModel.EscapeJson(encPath)}\",\"password\":\"HasłoŁódź!42\"}}");
    Require(
        permDec.IsOk
            && permDec.Json.Contains("\"ok\":true", StringComparison.Ordinal)
            && !permDec.Json.Contains(".mdenc", StringComparison.Ordinal),
        $"Rust encryption.decryptNotePermanently failed: {permDec}");
    BrulionRpcResponse decryptedRead = rustRouter.CallRustSessionRaw(
        "page.read",
        $"{{\"pageId\":\"{BrulionViewModel.EscapeJson(secretPageId)}\"}}");
    Require(
        decryptedRead.IsOk && decryptedRead.Json.Contains("Zażółć gęślą jaźń ąćęłńóśźż", StringComparison.Ordinal),
        $"Permanently decrypted note lost Polish UTF-8 content: {decryptedRead}");

    // App Lock PIN round-trip via audited Rust FFI + ViewModel App Lock cover state (zero plaintext leak, zero PIN echo)
    using var hybridVmLive = new BrulionViewModel(
        BrulionSession.OpenMemory(BrulionPlatform.Windows),
        rustRouter,
        ownsRouter: false);
    Require(
        hybridVmLive.IsRustCryptoAttached && hybridVmLive.IsRustHostEffectAttached,
        "Live hybrid VM must report IsRustCryptoAttached=true and IsRustHostEffectAttached=true");
    Require(
        hybridVmLive.CryptoTcbBannerText.Contains("ABI v1", StringComparison.Ordinal)
            && hybridVmLive.CryptoTcbBannerText.Contains("HostEffects", StringComparison.Ordinal),
        $"Unexpected live banner: {hybridVmLive.CryptoTcbBannerText}");

    _ = hybridVmLive.CreateVault("/hybrid-lock-łódź");
    _ = hybridVmLive.CreatePage("Tajna_Notatka.md", "# Poufne\nSekretna treść: zażółć gęślą jaźń\n");
    Require(hybridVmLive.EditorContent.Contains("Sekretna treść", StringComparison.Ordinal),
        "Hybrid VM editor must hold plaintext before lock");

    const string livePin = "7391";
    const string wrongPin = "0000";
    BrulionRpcResponse cfgLock = hybridVmLive.ConfigureAppLock(livePin, idleTimeoutMinutes: 5);
    Require(cfgLock.IsOk, $"Hybrid ConfigureAppLock failed: {cfgLock}");
    Require(!hybridVmLive.AppLockAnnouncement.Contains(livePin, StringComparison.Ordinal),
        "ConfigureAppLock announcement must never echo PIN");

    BrulionRpcResponse doLock = hybridVmLive.LockApp();
    Require(doLock.IsOk && hybridVmLive.IsAppLocked && hybridVmLive.TrayAndQuit.IsAppLocked,
        $"Hybrid LockApp failed: {doLock}");
    // Zero plaintext leaked while locked; focus locked onto PIN box; overlays & Escape refused!
    Require(
        string.IsNullOrEmpty(hybridVmLive.EditorContent)
            && hybridVmLive.TreeJson == "{}"
            && hybridVmLive.ActiveViewPayloadJson == "{}"
            && hybridVmLive.SearchResultsJson == "[]"
            && hybridVmLive.TreeItems.Count == 0
            && hybridVmLive.Tasks.Count == 0
            && hybridVmLive.AllPages.Count == 0
            && hybridVmLive.SearchHits.Count == 0
            && hybridVmLive.Events.Count == 0
            && hybridVmLive.SettingsEntries.Count == 0,
        "LockApp MUST scrub all visible plaintext buffers and typed collections while locked");
    Require(hybridVmLive.FocusTargetAutomationId == "lock.pinInput",
        $"LockApp must focus lock.pinInput, got '{hybridVmLive.FocusTargetAutomationId}'");
    Require(!hybridVmLive.OpenCommandPalette(), "Command palette must be refused while locked");
    Require(!hybridVmLive.OpenAuxiliary(BrulionAuxiliaryView.LogsView).IsOk, "Auxiliary dialogs must be refused while locked");
    Require(!hybridVmLive.NavigateTo(BrulionDestinationKind.Journal).IsOk, "Navigation must be refused while locked");
    Require(!hybridVmLive.DismissActiveOverlay() && hybridVmLive.IsAppLocked,
        "Escape MUST NOT dismiss the App Lock cover");

    // Live EN -> PL -> DE App Lock announcement switch without echoing PIN
    _ = hybridVmLive.SetLocale("pl");
    Require(hybridVmLive.AppLockAnnouncement == "Brulion jest zablokowany"
        && !hybridVmLive.AppLockAnnouncement.Contains(livePin, StringComparison.Ordinal),
        $"PL AppLockAnnouncement mismatch: '{hybridVmLive.AppLockAnnouncement}'");
    _ = hybridVmLive.SetLocale("de");
    Require(hybridVmLive.AppLockAnnouncement == "Brulion ist gesperrt",
        $"DE AppLockAnnouncement mismatch: '{hybridVmLive.AppLockAnnouncement}'");
    _ = hybridVmLive.SetLocale("en");

    BrulionRpcResponse badPin = hybridVmLive.UnlockApp(wrongPin);
    Require(
        badPin.IsOk
            && badPin.Json.Contains("\"unlocked\":false", StringComparison.Ordinal)
            && hybridVmLive.IsAppLocked
            && !string.IsNullOrWhiteSpace(hybridVmLive.AppLockErrorText)
            && !hybridVmLive.AppLockErrorText.Contains(wrongPin, StringComparison.Ordinal)
            && !hybridVmLive.AppLockAnnouncement.Contains(wrongPin, StringComparison.Ordinal),
        $"Wrong PIN must stay locked with assertive error and zero PIN echo: {badPin}");

    BrulionRpcResponse goodPin = hybridVmLive.UnlockApp(livePin);
    Require(
        goodPin.IsOk
            && goodPin.Json.Contains("\"unlocked\":true", StringComparison.Ordinal)
            && !hybridVmLive.IsAppLocked
            && !hybridVmLive.TrayAndQuit.IsAppLocked
            && hybridVmLive.FocusTargetAutomationId == "editor.body"
            && !hybridVmLive.AppLockAnnouncement.Contains(livePin, StringComparison.Ordinal),
        $"Right PIN failed to unlock cleanly: {goodPin}");

    // Exercise BrulionViewModel E2EE note wrappers live against audited Rust FFI (zero password echo)
    const string vmNotePw = "HasłoViewModel!77";
    BrulionRpcResponse vmEnc = hybridVmLive.EncryptNote(secretPageId, vmNotePw, "vm-hint");
    Require(vmEnc.IsOk && !hybridVmLive.LiveAnnouncementText.Contains(vmNotePw, StringComparison.Ordinal),
        $"ViewModel EncryptNote failed or echoed password: {vmEnc}");
    string vmEncPath;
    using (JsonDocument vmEncDoc = JsonDocument.Parse(vmEnc.Json))
    {
        vmEncPath = vmEncDoc.RootElement.GetProperty("path").GetString() ?? "";
    }
    Require(vmEncPath.EndsWith(".mdenc", StringComparison.Ordinal), $"ViewModel EncryptNote expected .mdenc path: {vmEnc.Json}");
    BrulionRpcResponse vmLock = hybridVmLive.LockNote(vmEncPath);
    Require(vmLock.IsOk, $"ViewModel LockNote failed: {vmLock}");
    BrulionRpcResponse vmBadUnlock = hybridVmLive.UnlockNote(vmEncPath, "złe-vm-hasło");
    Require(
        (!vmBadUnlock.IsOk || vmBadUnlock.Json.Contains("\"ok\":false", StringComparison.Ordinal))
            && !hybridVmLive.LiveAnnouncementText.Contains("złe-vm-hasło", StringComparison.Ordinal),
        $"ViewModel UnlockNote with wrong password must fail without echoing password: {vmBadUnlock}");
    BrulionRpcResponse vmGoodUnlock = hybridVmLive.UnlockNote(vmEncPath, vmNotePw);
    Require(
        vmGoodUnlock.IsOk
            && hybridVmLive.EditorContent.Contains("Zażółć gęślą jaźń ąćęłńóśźż", StringComparison.Ordinal)
            && !hybridVmLive.LiveAnnouncementText.Contains(vmNotePw, StringComparison.Ordinal),
        $"ViewModel UnlockNote failed to restore Polish UTF-8 cleanly: {vmGoodUnlock}");
    BrulionRpcResponse vmLockAfterUnlock = hybridVmLive.LockNote(vmEncPath);
    Require(vmLockAfterUnlock.IsOk && string.IsNullOrEmpty(hybridVmLive.EditorContent),
        "ViewModel LockNote on active unlocked .mdenc note must scrub EditorContent to empty");
    BrulionRpcResponse vmPermDec = hybridVmLive.DecryptNotePermanently(vmEncPath, vmNotePw);
    Require(
        vmPermDec.IsOk
            && !vmPermDec.Json.Contains(".mdenc", StringComparison.Ordinal)
            && !hybridVmLive.LiveAnnouncementText.Contains(vmNotePw, StringComparison.Ordinal),
        $"ViewModel DecryptNotePermanently failed: {vmPermDec}");

    // Live brulion_session_host_effect tests:
    // (a) Luau Polish UTF-8 execution
    BrulionHybridRpcResult luauRoute = rustRouter.CallHostEffect(
        "host_sandbox_vm_required",
        "{\"op\":\"luau_eval\",\"code\":\"return { sum = 20 + 22, greeting = \\\"zażółć gęślą jaźń ąćęłńóśźż\\\" }\",\"name\":\"winui3-luau\"}");
    Require(luauRoute.Route == BrulionHybridRoute.RustHostEffect && luauRoute.Response.IsOk, $"Luau host effect failed: {luauRoute}");
    using (JsonDocument luauDoc = JsonDocument.Parse(luauRoute.Response.Json))
    {
        Require(luauDoc.RootElement.GetProperty("engine").GetString() == "luau", $"Expected luau engine: {luauRoute.Response.Json}");
        Require(luauDoc.RootElement.GetProperty("value").GetProperty("sum").GetInt32() == 42, $"Expected sum=42: {luauRoute.Response.Json}");
        Require(
            luauDoc.RootElement.GetProperty("value").GetProperty("greeting").GetString() == "zażółć gęślą jaźń ąćęłńóśźż",
            $"Luau lost Polish UTF-8: {luauRoute.Response.Json}");
    }

    // (b) wasmi 4 built-in plugins (list, inspect all 4 in PL, render view on nawyki)
    BrulionRpcResponse wasmList = hybridVmLive.CallHostEffect("host_sandbox_vm_required", "{\"op\":\"wasm_list\"}");
    Require(wasmList.IsOk, $"wasm_list host effect failed: {wasmList}");
    string[] expectedPlugins = ["silownia", "asystent", "nawyki", "fiszki"];
    using (JsonDocument wlDoc = JsonDocument.Parse(wasmList.Json))
    {
        Require(wlDoc.RootElement.GetProperty("engine").GetString() == "wasmi", $"Expected wasmi engine: {wasmList.Json}");
        Require(wlDoc.RootElement.GetProperty("count").GetInt32() == 4, $"Expected 4 built-in plugins: {wasmList.Json}");
        string[] foundIds = wlDoc.RootElement.GetProperty("plugins").EnumerateArray()
            .Select(p => p.GetProperty("id").GetString() ?? "")
            .ToArray();
        Require(expectedPlugins.All(id => foundIds.Contains(id)), $"Missing built-in WASM plugin(s) in: {wasmList.Json}");
    }
    string? nawykiFirstView = null;
    foreach (string pluginId in expectedPlugins)
    {
        BrulionRpcResponse insp = hybridVmLive.CallHostEffect(
            "host_sandbox_vm_required",
            $"{{\"op\":\"wasm_inspect\",\"pluginId\":\"{pluginId}\",\"language\":\"pl\"}}");
        Require(insp.IsOk, $"wasm_inspect failed for {pluginId}: {insp}");
        using JsonDocument inspDoc = JsonDocument.Parse(insp.Json);
        Require(inspDoc.RootElement.GetProperty("pluginId").GetString() == pluginId, $"pluginId mismatch: {insp.Json}");
        int cmdCount = inspDoc.RootElement.TryGetProperty("commands", out JsonElement cmds) && cmds.ValueKind == JsonValueKind.Array
            ? cmds.GetArrayLength()
            : 0;
        int viewCount = inspDoc.RootElement.TryGetProperty("views", out JsonElement views) && views.ValueKind == JsonValueKind.Array
            ? views.GetArrayLength()
            : 0;
        Require(cmdCount > 0 || viewCount > 0, $"Built-in plugin '{pluginId}' exposed no commands or views: {insp.Json}");
        if (pluginId == "nawyki" && viewCount > 0)
        {
            nawykiFirstView = views[0].GetProperty("name").GetString();
        }
    }
    Require(!string.IsNullOrEmpty(nawykiFirstView), "Expected built-in 'nawyki' to expose at least one view");
    BrulionRpcResponse nawykiRender = hybridVmLive.CallHostEffect(
        "host_sandbox_vm_required",
        $"{{\"op\":\"wasm_render_view\",\"pluginId\":\"nawyki\",\"view\":\"{BrulionViewModel.EscapeJson(nawykiFirstView!)}\",\"language\":\"pl\",\"params\":{{}}}}");
    Require(nawykiRender.IsOk, $"wasm_render_view failed for nawyki: {nawykiRender}");
    using (JsonDocument nrDoc = JsonDocument.Parse(nawykiRender.Json))
    {
        Require(
            nrDoc.RootElement.GetProperty("engine").GetString() == "wasmi"
                && nrDoc.RootElement.GetProperty("ok").GetBoolean()
                && nrDoc.RootElement.GetProperty("pluginId").GetString() == "nawyki",
            $"Unexpected nawyki render payload: {nawykiRender.Json}");
    }

    // (c) SSRF & plaintext HTTP refusal through host_tls_required
    BrulionRpcResponse safeUrl = hybridVmLive.CallHostEffect(
        "host_tls_required",
        "{\"op\":\"validate_url\",\"url\":\"https://example.com/api\"}");
    Require(safeUrl.IsOk && safeUrl.Json.Contains("\"ssrfSafe\":true", StringComparison.Ordinal), $"Expected safe HTTPS URL: {safeUrl}");

    BrulionRpcResponse httpUrl = hybridVmLive.CallHostEffect(
        "host_tls_required",
        "{\"op\":\"validate_url\",\"url\":\"http://example.com/api\"}");
    Require(
        httpUrl.Status == BrulionStatus.RpcError && httpUrl.ExtractErrorCode() == "plaintext_http_rejected",
        $"Plaintext HTTP must be rejected: {httpUrl}");

    string[] ssrfUrls =
    [
        "https://127.0.0.1/internal",
        "https://10.20.30.40/admin",
        "https://192.168.0.1/router",
        "https://169.254.169.254/latest/meta-data/",
        "https://localhost/secret",
        "https://[::1]/secret",
    ];
    foreach (string badUrl in ssrfUrls)
    {
        BrulionRpcResponse blocked = hybridVmLive.CallHostEffect(
            "host_tls_required",
            $"{{\"op\":\"validate_url\",\"url\":\"{badUrl}\"}}");
        Require(
            blocked.Status == BrulionStatus.RpcError && blocked.ExtractErrorCode() == "ssrf_blocked",
            $"SSRF URL '{badUrl}' must be blocked: {blocked}");
    }
    BrulionRpcResponse blockedReq = hybridVmLive.CallHostEffect(
        "host_tls_required",
        "{\"op\":\"request\",\"url\":\"https://127.0.0.1:9/boom\"}");
    Require(
        blockedReq.Status == BrulionStatus.RpcError && blockedReq.ExtractErrorCode() == "ssrf_blocked",
        $"Loopback TLS request must be blocked before opening socket: {blockedReq}");

    // Honest structured errors for missing-op live runtimes, delegate_rust_ffi, and unknown host effect kind
    foreach ((string effectKind, string expectedCode) in new[]
    {
        ("host_pty_required", "invalid_payload"),
        ("host_stt_runtime_required", "invalid_payload"),
        ("host_llm_provider_required", "invalid_payload"),
        ("delegate_rust_ffi", "delegate_rust_ffi"),
    })
    {
        BrulionRpcResponse honestErr = hybridVmLive.CallHostEffect(effectKind, "{}");
        Require(
            honestErr.Status == BrulionStatus.RpcError && honestErr.ExtractErrorCode() == expectedCode,
            $"Expected honest '{expectedCode}' error for '{effectKind}': {honestErr}");
    }
    BrulionRpcResponse unknownEffect = hybridVmLive.CallHostEffect("nonexistent_effect_xyz", "{}");
    Require(
        unknownEffect.Status == BrulionStatus.RpcError && unknownEffect.ExtractErrorCode() == "unknown_host_effect",
        $"Expected unknown_host_effect error: {unknownEffect}");

    // (d) App Lock refusal for sensitive host effects until unlocked
    BrulionRpcResponse relock = rustRouter.RouteCryptoRpc("lock.lock", "{}");
    Require(relock.IsOk && relock.Json.Contains("\"locked\":true", StringComparison.Ordinal), $"Rust relock failed: {relock}");
    (string Kind, string Payload)[] lockSensitiveEffects =
    [
        ("host_sandbox_vm_required", "{\"op\":\"luau_eval\",\"code\":\"return 1\"}"),
        ("host_tls_required", "{\"op\":\"validate_url\",\"url\":\"https://example.com\"}"),
        ("host_os_adapter_required", "{\"op\":\"vault_reveal_path\",\"relPath\":\"Projekty/Żółw.md\"}"),
        ("host_os_adapter_required", "{\"op\":\"keychain_get\",\"key\":\"secret\"}"),
    ];
    foreach ((string kind, string payload) in lockSensitiveEffects)
    {
        BrulionRpcResponse refused = hybridVmLive.CallHostEffect(kind, payload);
        Require(
            refused.Status == BrulionStatus.RpcError && refused.ExtractErrorCode() == "app_locked",
            $"Expected app_locked refusal for '{kind}' while locked: {refused}");
    }
    BrulionRpcResponse postEffectUnlock = rustRouter.RouteCryptoRpc("lock.unlock", "{\"passphrase\":\"7391\"}");
    Require(
        postEffectUnlock.IsOk && postEffectUnlock.Json.Contains("\"unlocked\":true", StringComparison.Ordinal),
        $"Unlock after App Lock host-effect checks failed: {postEffectUnlock}");
    BrulionRpcResponse luauAfterUnlock = hybridVmLive.CallHostEffect(
        "host_sandbox_vm_required",
        "{\"op\":\"luau_eval\",\"code\":\"return 7 * 6\"}");
    Require(
        luauAfterUnlock.IsOk && luauAfterUnlock.Json.Contains("\"value\":42", StringComparison.Ordinal),
        $"Luau must resume after unlock: {luauAfterUnlock}");

    // (e) Live Rust FFI PTY lifecycle via ViewModel (NO mock stub — real exec_pty_runtime)
    string livePtyCwd = Path.GetTempPath();
    BrulionRpcResponse livePtyOpen = hybridVmLive.OpenPtySession(80, 24, livePtyCwd);
    Require(
        livePtyOpen.IsOk && hybridVmLive.PtyIsOpen && !string.IsNullOrWhiteSpace(hybridVmLive.PtySessionId),
        $"Live Rust FFI OpenPtySession failed: {livePtyOpen} err={hybridVmLive.PtyErrorMessage}");
    const string winuiPtyMarker = "WINUI3_PTY_ąćęłńóśźż";
    BrulionRpcResponse livePtyWrite = hybridVmLive.SendPtyInput($"printf '{winuiPtyMarker}\\n'\n");
    Require(livePtyWrite.IsOk, $"Live Rust FFI SendPtyInput failed: {livePtyWrite}");
    bool sawWinuiMarker = hybridVmLive.PtyOutputLines.Any(l => l.Text.Contains(winuiPtyMarker, StringComparison.Ordinal));
    DateTime markerDeadline = DateTime.UtcNow.AddSeconds(8);
    while (!sawWinuiMarker && DateTime.UtcNow < markerDeadline)
    {
        BrulionRpcResponse readResp = hybridVmLive.ReadCodePty(250);
        Require(readResp.IsOk, $"Live Rust FFI ReadCodePty failed: {readResp}");
        sawWinuiMarker = hybridVmLive.PtyOutputLines.Any(l => l.Text.Contains(winuiPtyMarker, StringComparison.Ordinal));
        if (!sawWinuiMarker)
        {
            System.Threading.Thread.Sleep(25);
        }
    }
    Require(
        sawWinuiMarker,
        $"Live Rust FFI ReadCodePty did not surface Polish UTF-8 marker '{winuiPtyMarker}'. Lines: {string.Join(" | ", hybridVmLive.PtyOutputLines.Select(l => l.Text))}");
    BrulionRpcResponse livePtyResize = hybridVmLive.ResizePtySession(100, 30);
    Require(
        livePtyResize.IsOk && hybridVmLive.PtyCols == 100 && hybridVmLive.PtyRows == 30,
        $"Live Rust FFI ResizePtySession failed: {livePtyResize}");
    BrulionRpcResponse livePtyClose = hybridVmLive.ClosePtySession();
    Require(
        livePtyClose.IsOk && !hybridVmLive.PtyIsOpen && string.IsNullOrEmpty(hybridVmLive.PtySessionId),
        $"Live Rust FFI ClosePtySession failed: {livePtyClose}");

    // Live Rust FFI natural exit (`running: false`) must transition cleanly to Closed
    BrulionRpcResponse exitOpen = hybridVmLive.OpenPtySession(80, 24, livePtyCwd);
    Require(exitOpen.IsOk && hybridVmLive.PtyIsOpen, $"Live Rust FFI OpenPtySession (exit check) failed: {exitOpen}");
    Require(hybridVmLive.SendPtyInput("exit 0\n").IsOk, "Live Rust FFI SendPtyInput('exit 0') failed");
    BrulionRpcResponse? lastExitRead = null;
    DateTime exitDeadline = DateTime.UtcNow.AddSeconds(8);
    while (hybridVmLive.PtyIsOpen && DateTime.UtcNow < exitDeadline)
    {
        lastExitRead = hybridVmLive.ReadCodePty(250);
        if (hybridVmLive.PtyIsOpen)
        {
            System.Threading.Thread.Sleep(25);
        }
    }
    Require(
        !hybridVmLive.PtyIsOpen && hybridVmLive.PtyState == BrulionPtySessionState.Closed && string.IsNullOrEmpty(hybridVmLive.PtySessionId),
        $"Live PTY natural exit must close session honestly: state={hybridVmLive.PtyState} sid={hybridVmLive.PtySessionId} lastRead={lastExitRead?.Json}");

    // Live App Lock scrubbing + refusal of ALL PTY operations while locked
    Require(hybridVmLive.OpenPtySession(80, 24, livePtyCwd).IsOk && hybridVmLive.PtyIsOpen, "Live PTY open before App Lock failed");
    Require(hybridVmLive.SendPtyInput("printf 'SECRET_LOCK_CHECK\\n'\n").IsOk, "Live PTY write before App Lock failed");
    _ = hybridVmLive.ReadCodePty(200);
    hybridVmLive.PtyInputText = "tajny-token";
    BrulionRpcResponse liveLockForPty = hybridVmLive.LockApp();
    Require(liveLockForPty.IsOk && hybridVmLive.IsAppLocked, $"Live LockApp failed: {liveLockForPty}");
    Require(
        hybridVmLive.PtyOutputLines.Count == 0 && !hybridVmLive.PtyIsOpen
            && string.IsNullOrEmpty(hybridVmLive.PtySessionId) && string.IsNullOrEmpty(hybridVmLive.PtyInputText),
        "Live LockApp must scrub PTY output buffer, session ID, and input text");
    Require(!hybridVmLive.OpenPtySession().IsOk && hybridVmLive.OpenPtySession().ExtractErrorCode() == "app_locked", "OpenPtySession must refuse while locked");
    Require(!hybridVmLive.SendPtyInput("ls\n").IsOk && hybridVmLive.SendPtyInput("ls\n").ExtractErrorCode() == "app_locked", "SendPtyInput must refuse while locked");
    Require(!hybridVmLive.ReadCodePty().IsOk && hybridVmLive.ReadCodePty().ExtractErrorCode() == "app_locked", "ReadCodePty must refuse while locked");
    Require(!hybridVmLive.ResizePtySession(90, 25).IsOk && hybridVmLive.ResizePtySession(90, 25).ExtractErrorCode() == "app_locked", "ResizePtySession must refuse while locked");
    Require(!hybridVmLive.ClosePtySession().IsOk && hybridVmLive.ClosePtySession().ExtractErrorCode() == "app_locked", "ClosePtySession must refuse while locked");
    BrulionRpcResponse liveUnlockAfterPty = hybridVmLive.UnlockApp("7391");
    Require(liveUnlockAfterPty.IsOk && !hybridVmLive.IsAppLocked, $"Live UnlockApp after PTY lock check failed: {liveUnlockAfterPty}");

    hostEffectRoundTripVerified = true;

    // Double-dispose safety & post-dispose guard on router
    rustRouter.Dispose();
    rustRouter.Dispose();
    bool routerThrewDisposed = false;
    try
    {
        _ = rustRouter.RouteCryptoRpc("lock.status", "{}");
    }
    catch (ObjectDisposedException)
    {
        routerThrewDisposed = true;
    }
    Require(routerThrewDisposed, "Disposed BrulionHybridRouter must throw ObjectDisposedException");
    bool hostEffectThrewDisposed = false;
    try
    {
        _ = rustRouter.ExecuteHostEffect("host_pty_required", "{}");
    }
    catch (ObjectDisposedException)
    {
        hostEffectThrewDisposed = true;
    }
    Require(hostEffectThrewDisposed, "Disposed BrulionHybridRouter.ExecuteHostEffect must throw ObjectDisposedException");
    rustRoundTripVerified = true;
}

// 17. Two-phase event polling & monotonic persistence revision
string eventsJson = vm.PollEvents();
Require(eventsJson.StartsWith("[", StringComparison.Ordinal), $"pollEvents must return JSON array: {eventsJson}");
Require(vm.PersistenceRev >= 1UL, $"Expected persistenceRev >= 1, got {vm.PersistenceRev}");
using (JsonDocument _ = JsonDocument.Parse(eventsJson)) { }

// 17b. Typed domain models, resilient decoders & interactive ViewModel workflows (Polish UTF-8 ąćęłńóśźż)
{
    // (a) Resilient decoding: empty, whitespace, malformed JSON never throws
    foreach (string badJson in new[] { "", "   ", "{broken", "null", "42" })
    {
        Require(BrulionJsonDecoders.DecodeTreeRaw(badJson).Pages.Count == 0, $"Malformed tree should yield empty: '{badJson}'");
        Require(BrulionJsonDecoders.DecodeTasks(badJson).Count == 0, $"Malformed tasks should yield empty: '{badJson}'");
        Require(BrulionJsonDecoders.DecodeAllPages(badJson).Count == 0, $"Malformed pages should yield empty: '{badJson}'");
        Require(BrulionJsonDecoders.DecodeSearchHits(badJson).Count == 0, $"Malformed search should yield empty: '{badJson}'");
        Require(BrulionJsonDecoders.DecodeTags(badJson).Count == 0, $"Malformed tags should yield empty: '{badJson}'");
        Require(BrulionJsonDecoders.DecodeCalendarItems(badJson).Count == 0, $"Malformed calendar should yield empty: '{badJson}'");
        Require(BrulionJsonDecoders.DecodeFlashcards(badJson).Count == 0, $"Malformed flashcards should yield empty: '{badJson}'");
        Require(BrulionJsonDecoders.DecodeHabits(badJson).Count == 0, $"Malformed habits should yield empty: '{badJson}'");
        Require(BrulionJsonDecoders.DecodeBackups(badJson).Count == 0, $"Malformed backups should yield empty: '{badJson}'");
        Require(BrulionJsonDecoders.DecodeDiagLogs(badJson).Count == 0, $"Malformed logs should yield empty: '{badJson}'");
        Require(BrulionJsonDecoders.DecodeSettingsEntries(badJson).Count == 0, $"Malformed settings should yield empty: '{badJson}'");
        Require(BrulionJsonDecoders.DecodeEvents(badJson).Count == 0, $"Malformed events should yield empty: '{badJson}'");
    }

    // (b) Nested result_json string envelope & Blood Date/DateTime struct decoding with Polish UTF-8
    const string nestedTasksEnvelope =
        "{\"ok\":true,\"result_json\":\"[{\\\"path\\\":\\\"Projekty/Łódź.md\\\",\\\"line_idx\\\":3,\\\"status\\\":{\\\"Open\\\":{}},\\\"priority\\\":{\\\"High\\\":{}},\\\"text\\\":\\\"Zażółć gęślą jaźń ąćęłńóśźż\\\",\\\"due\\\":{\\\"date\\\":{\\\"year\\\":2026,\\\"month\\\":12,\\\"day\\\":31}}}]\"}";
    List<BrulionTaskItemModel> decodedNestedTasks = BrulionJsonDecoders.DecodeTasks(nestedTasksEnvelope);
    Require(decodedNestedTasks.Count == 1, $"Expected 1 nested task, got {decodedNestedTasks.Count}");
    Require(decodedNestedTasks[0].Path == "Projekty/Łódź.md", "Nested task lost Polish path");
    Require(decodedNestedTasks[0].Text.Contains("ąćęłńóśźż", StringComparison.Ordinal), "Nested task lost Polish diacritics");
    Require(decodedNestedTasks[0].LineIdx == 3, "Nested task line_idx mismatch");
    Require(decodedNestedTasks[0].DueDate == "2026-12-31", $"Blood DateTime struct mismatch: '{decodedNestedTasks[0].DueDate}'");
    Require(!decodedNestedTasks[0].IsDone, "Open task should not be marked done");
    Require(decodedNestedTasks[0].Priority == "High", $"Expected priority High, got '{decodedNestedTasks[0].Priority}'");

    // (c) Nested Canvas & Base & Extension & Agent decoding
    const string canvasJson =
        "{\"nodes\":[{\"id\":\"n1\",\"kind\":\"text\",\"text\":\"Węzeł żółć\",\"x\":10,\"y\":20,\"width\":200,\"height\":100}],\"edges\":[{\"id\":\"e1\",\"from_node\":\"n1\",\"to_node\":\"n2\",\"label\":\"łączy\"}]}";
    BrulionCanvasDocModel canvasDoc = BrulionJsonDecoders.DecodeCanvasDoc("Tablica/Plan.canvas", canvasJson);
    Require(canvasDoc.Nodes.Count == 1 && canvasDoc.Nodes[0].DisplayLabel == "Węzeł żółć", "Canvas node decode mismatch");
    Require(canvasDoc.Edges.Count == 1 && canvasDoc.Edges[0].DisplayLabel.Contains("łączy", StringComparison.Ordinal), "Canvas edge decode mismatch");

    const string baseEvalJson =
        "{\"view_name\":\"Projekty\",\"view_type\":\"Table\",\"notice\":\"\",\"total_matched\":1,\"columns\":[{\"id\":\"title\",\"label\":\"Tytuł\",\"is_formula\":false}],\"rows\":[{\"path\":\"Łódź.md\",\"title\":\"Łódź\",\"folder\":\"Projekty\",\"cells\":[{\"display\":\"Aktywny\"}]}]}";
    BrulionBaseResultModel baseRes = BrulionJsonDecoders.DecodeBaseResult("projekty.base", baseEvalJson);
    Require(baseRes.Rows.Count == 1 && baseRes.Rows[0].CellsSummary == "Aktywny", "Base row decode mismatch");

    const string extJson =
        "[{\"id\":\"nawyki\",\"name\":\"Nawyki\",\"description\":\"Śledzenie nawyków\",\"path\":\"Plugins/Nawyki.md\",\"kind\":{\"WasmPlugin\":{}},\"enabled\":true,\"approved\":true,\"overridden\":false,\"declared_permissions\":[\"notes:read\"]}]";
    List<BrulionExtensionModel> exts = BrulionJsonDecoders.DecodeExtensions(extJson);
    Require(exts.Count == 1 && exts[0].Enabled && exts[0].Approved && exts[0].Kind == "WasmPlugin", "Extension decode mismatch");

    // (d) Live ViewModel typed workflows in pure Blood in-memory session
    using var domainVm = BrulionViewModel.CreateInMemory(BrulionPlatform.Windows);
    _ = domainVm.CreateVault("/winui-interactive-łódź");
    _ = domainVm.CreatePage("Projekty/Łódź-Plan.md", "# Łódź Plan\nPowiązane z [[Kraków-Żółw]] #łódź\n- [ ] Napisać testy ąćęłńóśźż\n");
    _ = domainVm.CreatePage("Projekty/Kraków-Żółw.md", "# Kraków Żółw\nNotatka testowa\n");
    _ = domainVm.CreatePage("Fiszki.md", "# Fiszki\nCzym jest Brulion? :: Prywatny notatnik offline-first ąćęłńóśźż #flashcard\n");

    // Collapsible tree items
    Require(domainVm.TreeItems.Any(t => t.IsFolder && t.Path == "Projekty"), "TreeItems missing folder 'Projekty'");
    Require(domainVm.TreeItems.Any(t => !t.IsFolder && t.Path == "Projekty/Łódź-Plan.md"), "TreeItems missing Polish note");
    domainVm.ToggleFolderExpanded("Projekty");
    Require(!domainVm.TreeItems.Any(t => !t.IsFolder && t.Path == "Projekty/Łódź-Plan.md"), "Collapsing folder must hide children");
    domainVm.RefreshState();
    Require(!domainVm.TreeItems.Any(t => !t.IsFolder && t.Path == "Projekty/Łódź-Plan.md"), "Collapsed folder must stay collapsed after RefreshState");
    domainVm.ToggleFolderExpanded("Projekty");
    Require(domainVm.TreeItems.Any(t => !t.IsFolder && t.Path == "Projekty/Łódź-Plan.md"), "Re-expanding folder must restore children");

    // OpenNote via tree
    BrulionRpcResponse openResp = domainVm.OpenNote("Projekty/Kraków-Żółw.md");
    Require(openResp.IsOk && domainVm.ActivePageId == "Projekty/Kraków-Żółw.md", "OpenNote failed to load Polish note");
    Require(domainVm.EditorContent.Contains("Kraków Żółw", StringComparison.Ordinal), "OpenNote content mismatch");

    // AllPages, Search, Tags, Graph
    _ = domainVm.NavigateTo(BrulionDestinationKind.AllPages);
    Require(domainVm.AllPages.Count >= 3, $"Expected >=3 AllPages entries, got {domainVm.AllPages.Count}");
    _ = domainVm.Search("ąćęłńóśźż");
    Require(domainVm.SearchHits.Count >= 1 && domainVm.SearchHits.Any(h => h.Path == "Projekty/Łódź-Plan.md"), "SearchHits missing Polish hit");
    _ = domainVm.NavigateTo(BrulionDestinationKind.Tags);
    Require(domainVm.Tags.Any(t => t.Tag.Contains("łódź", StringComparison.OrdinalIgnoreCase)), "Tags missing #łódź");
    domainVm.SelectTag(domainVm.Tags.First(t => t.Tag.Contains("łódź", StringComparison.OrdinalIgnoreCase)).Tag);
    Require(domainVm.TagMatchingPages.Contains("Projekty/Łódź-Plan.md"), "TagMatchingPages missing matching note");
    _ = domainVm.NavigateTo(BrulionDestinationKind.Graph);
    Require(domainVm.GraphData.Nodes.Count >= 2 && domainVm.GraphData.Edges.Count >= 1, "GraphData missing nodes/edges");

    // Interactive Tasks toggle
    _ = domainVm.NavigateTo(BrulionDestinationKind.Tasks);
    BrulionTaskItemModel polishTask = domainVm.Tasks.First(t => t.Text.Contains("Napisać testy", StringComparison.Ordinal));
    Require(!polishTask.IsDone, "Expected initial Polish task to be open");
    _ = domainVm.ToggleTask(polishTask.Path, polishTask.LineIdx);
    Require(domainVm.Tasks.First(t => t.Path == polishTask.Path && t.LineIdx == polishTask.LineIdx).IsDone,
        "ToggleTask must update typed Tasks collection to IsDone=true");

    // Habits create & toggle
    BrulionRpcResponse habitCreate = domainVm.CreateHabit("Ćwiczenia poranne", "daily");
    Require(habitCreate.IsOk && domainVm.Habits.Any(h => h.Name.Contains("Ćwiczenia", StringComparison.Ordinal)), "CreateHabit failed");
    BrulionRpcResponse habitToggle = domainVm.ToggleHabit("Ćwiczenia poranne");
    Require(habitToggle.IsOk, "ToggleHabit failed");

    // Gym set & weight logging
    BrulionRpcResponse gymSetResp = domainVm.LogGymSet("Przysiad", 100.0, 5, 3);
    Require(gymSetResp.IsOk && domainVm.GymSummary.SessionCount >= 1 && domainVm.GymSummary.TotalTonnageKg > 0, "LogGymSet failed to update GymSummary");
    BrulionRpcResponse gymWeightResp = domainVm.LogGymWeight(82.5);
    Require(gymWeightResp.IsOk && domainVm.GymSummary.LatestWeightKg is >= 82.0 and <= 83.0, "LogGymWeight failed to update GymSummary");

    // Flashcards decode & review (reveal + grade)
    _ = domainVm.NavigateTo(BrulionDestinationKind.Flashcards);
    if (domainVm.CurrentFlashcard is BrulionFlashcardModel card)
    {
        Require(!domainVm.IsFlashcardAnswerRevealed, "Flashcard answer must start hidden");
        domainVm.RevealFlashcardAnswer();
        Require(domainVm.IsFlashcardAnswerRevealed, "RevealFlashcardAnswer must expose answer");
        BrulionRpcResponse revResp = domainVm.ReviewFlashcard(card.Id, "good");
        Require(revResp.IsOk, $"ReviewFlashcard failed: {revResp}");
    }

    // WebViewer fail-closed boundary & honest status
    BrulionRpcResponse wvResp = domainVm.CheckWebViewerUrl("https://example.invalid/test.png");
    Require(!wvResp.IsOk && domainVm.WebViewerStatus is { IsAllowed: false }, "WebViewer must fail closed without TLS host");

    // Auxiliary structured dialogs: StartView, BackupsView (create + restore), LogsView (append + refresh + clear), ScanView (fail-closed)
    _ = domainVm.OpenAuxiliary(BrulionAuxiliaryView.StartView);
    Require(domainVm.EngineStatus is { Available: true, RpcCount: > 0 }, "StartView EngineStatus decode failed");
    domainVm.CloseAuxiliary();

    _ = domainVm.OpenAuxiliary(BrulionAuxiliaryView.BackupsView);
    BrulionRpcResponse bkCreate = domainVm.CreateBackup();
    Require(bkCreate.IsOk && domainVm.Backups.Count >= 1, "BackupsView CreateBackup failed to populate Backups collection");
    domainVm.CloseAuxiliary();

    _ = domainVm.AppendDiagLog("info", "winui3-test", "Sprawdzenie logów ąćęłńóśźż");
    _ = domainVm.OpenAuxiliary(BrulionAuxiliaryView.LogsView);
    Require(domainVm.DiagLogs.Any(l => l.Message.Contains("ąćęłńóśźż", StringComparison.Ordinal)), "LogsView missing Polish diagnostic log");
    _ = domainVm.ClearDiagLogs();
    Require(domainVm.DiagLogs.Count == 0, "ClearDiagLogs must empty DiagLogs");
    domainVm.CloseAuxiliary();

    _ = domainVm.OpenAuxiliary(BrulionAuxiliaryView.ScanView);
    Require(!string.IsNullOrWhiteSpace(domainVm.ScanStatusMessage), "ScanView must populate honest fail-closed message");
    domainVm.CloseAuxiliary();

    // Structured Settings entries (no raw JSON braces/brackets)
    _ = domainVm.SelectSettingsSection(BrulionSettingsSectionId.About);
    Require(domainVm.SettingsEntries.Count > 0, "About settings section must decode structured entries");
    Require(domainVm.SettingsEntries.All(e => !e.DisplayLine.Contains('{') && !e.DisplayLine.Contains('}')),
        "SettingsEntries must never expose raw JSON braces");
    _ = domainVm.SelectSettingsSection(BrulionSettingsSectionId.Android);
    Require(domainVm.SettingsEntries.Count == 0 && domainVm.ActiveSectionIsAndroidOnly,
        "Android-only section must clear structured entries cleanly");

    // Structured Events decoded from live PollEvents
    _ = domainVm.PollEvents();
    Require(domainVm.Events.Count > 0, "PollEvents must populate typed Events collection");
    Require(domainVm.Events.All(ev => !string.IsNullOrWhiteSpace(ev.Summary) && !ev.Summary.Contains('{')),
        "Events summaries must not expose raw JSON braces");
}

// 18. Wave 1 — Interactive Block Outliner, Inline Markdown, Editable Bases & Host-wired PDF Rendering
{
    // 18a. Markdown block parsing & lossless LF/CRLF round-trip (including Polish UTF-8 diacritics)
    const string richMdLf =
        "---\nstatus: aktywny\nmiasto: Łódź\n---\n" +
        "# Zażółć gęślą jaźń\n" +
        "\n" +
        "- Parent bullet [[Gdańsk-Żółw|Gdańsk]] #łódź/projekty\n" +
        "  - Child bullet with **bold** and *italic* and `[[not-a-link]] #not-a-tag`\n" +
        "  - [ ] Task with [Docs](https://example.org/docs) ^blk-42\n" +
        "  - [x] Done item ((ref-99))\n" +
        "> [!NOTE] Uwaga żółć\n" +
        "> Continuation line ąćęłńóśźż\n" +
        "\n" +
        "> Plain quote\n" +
        "```rust\n# not a heading\n- not a bullet\n```\n" +
        "| Col A | Col B |\n| --- | --- |\n| 1 | 2 |\n" +
        "$$\nx^2 + y^2 = z^2\n$$\n" +
        "---\n" +
        "Plain paragraph\n";
    BrulionParsedDocument parsedLf = BrulionBlockParser.Parse(richMdLf);
    Require(parsedLf.LineEnding == "\n" && parsedLf.EndsWithNewline, "LF line ending metadata mismatch");
    Require(BrulionBlockParser.Serialize(parsedLf) == richMdLf, "LF Markdown round-trip must be lossless");
    Require(parsedLf.Blocks[0].Kind == BrulionBlockKind.Frontmatter, "Block 0 must be Frontmatter");
    Require(parsedLf.Blocks[1].Kind == BrulionBlockKind.Heading && parsedLf.Blocks[1].HeadingLevel == 1, "Block 1 must be H1");
    Require(parsedLf.Blocks[3].Kind == BrulionBlockKind.Bullet && parsedLf.Blocks[3].HasChildren, "Parent bullet must detect children");
    Require(parsedLf.Blocks[4].Kind == BrulionBlockKind.Bullet && parsedLf.Blocks[4].IndentLevel == 1, "Child bullet must have indent 1");
    Require(parsedLf.Blocks[5].Kind == BrulionBlockKind.Task && !parsedLf.Blocks[5].IsChecked, "Unchecked task mismatch");
    Require(parsedLf.Blocks[6].Kind == BrulionBlockKind.Task && parsedLf.Blocks[6].IsChecked, "Checked task mismatch");
    Require(parsedLf.Blocks[7].Kind == BrulionBlockKind.Callout && parsedLf.Blocks[7].LineCount == 2, "Callout multiline grouping mismatch");
    Require(parsedLf.Blocks[8].Kind == BrulionBlockKind.Blank, "Blank separator mismatch");
    Require(parsedLf.Blocks[9].Kind == BrulionBlockKind.Quote, "Plain quote mismatch");
    Require(parsedLf.Blocks[10].Kind == BrulionBlockKind.CodeFence && parsedLf.Blocks[10].Marker == "rust", "CodeFence mismatch");
    Require(parsedLf.Blocks[11].Kind == BrulionBlockKind.Table && parsedLf.Blocks[11].LineCount == 3, "Table grouping mismatch");
    Require(parsedLf.Blocks[12].Kind == BrulionBlockKind.Math && parsedLf.Blocks[12].LineCount == 3, "Math block mismatch");
    Require(parsedLf.Blocks[13].Kind == BrulionBlockKind.HorizontalRule, "HorizontalRule mismatch");
    Require(parsedLf.Blocks[14].Kind == BrulionBlockKind.Paragraph, "Paragraph mismatch");

    // CRLF preservation + empty / malformed notes
    string richMdCrlf = "# Tytuł\r\n- [ ] Zadanie ąćęłńóśźż\r\n";
    BrulionParsedDocument parsedCrlf = BrulionBlockParser.Parse(richMdCrlf);
    Require(parsedCrlf.LineEnding == "\r\n", "CRLF detection failed");
    Require(BrulionBlockParser.Serialize(parsedCrlf) == richMdCrlf, "CRLF round-trip must preserve CRLF");
    BrulionParsedDocument emptyDoc = BrulionBlockParser.Parse("");
    Require(emptyDoc.Blocks.Count == 0 && BrulionBlockParser.Serialize(emptyDoc) == "", "Empty note round-trip failed");
    const string malformedMd = "```python\nprint('unclosed')\n$$\nx + 1\n";
    BrulionParsedDocument malformedDoc = BrulionBlockParser.Parse(malformedMd);
    Require(malformedDoc.Blocks.Count == 1 && malformedDoc.Blocks[0].Kind == BrulionBlockKind.CodeFence, "Unclosed code fence must remain safe CodeFence");
    Require(BrulionBlockParser.Serialize(malformedDoc) == malformedMd, "Malformed unclosed fence round-trip failed");

    // 18b. Inline span parsing (wikilinks, aliases, tags, bold/italic/code, links, block refs, unclosed syntax)
    IReadOnlyList<BrulionInlineSpan> spans = BrulionBlockParser.ParseInlineSpans(
        "See [[Target]] and [[Path/Łódź|Zażółć]] #łódź/sub **bold** __b2__ *it* _i2_ `[[code]] #no` [Docs](https://x.io) ((blk1)) ^tail-2 foo#bar &#123; **unclosed [[open `tick [lbl](url");
    Require(spans.Any(s => s.Kind == BrulionInlineSpanKind.Wikilink && s.Target == "Target" && s.DisplayText == "Target"), "Plain wikilink missing");
    Require(spans.Any(s => s.Kind == BrulionInlineSpanKind.Wikilink && s.Target == "Path/Łódź" && s.DisplayText == "Zażółć"), "Aliased Polish wikilink missing");
    Require(spans.Any(s => s.Kind == BrulionInlineSpanKind.Tag && s.Target == "łódź/sub"), "Nested Polish tag missing");
    Require(!spans.Any(s => s.Kind == BrulionInlineSpanKind.Tag && (s.Target == "no" || s.Target == "bar" || s.Target == "123")), "False-positive tag parsed inside code, word, or HTML entity");
    Require(spans.Any(s => s.Kind == BrulionInlineSpanKind.Bold && s.DisplayText == "bold"), "Bold ** span missing");
    Require(spans.Any(s => s.Kind == BrulionInlineSpanKind.Bold && s.DisplayText == "b2"), "Bold __ span missing");
    Require(spans.Any(s => s.Kind == BrulionInlineSpanKind.Italic && s.DisplayText == "it"), "Italic * span missing");
    Require(spans.Any(s => s.Kind == BrulionInlineSpanKind.Italic && s.DisplayText == "i2"), "Italic _ span missing");
    Require(spans.Any(s => s.Kind == BrulionInlineSpanKind.Code && s.DisplayText == "[[code]] #no"), "Inline code must not parse nested wikilinks/tags");
    Require(spans.Any(s => s.Kind == BrulionInlineSpanKind.Link && s.DisplayText == "Docs" && s.Target == "https://x.io"), "External link missing");
    Require(spans.Any(s => s.Kind == BrulionInlineSpanKind.BlockRef && s.Target == "blk1"), "((block-ref)) missing");
    Require(spans.Any(s => s.Kind == BrulionInlineSpanKind.BlockRef && s.Target == "tail-2"), "^block-ref missing");

    // 18c. Live ViewModel Outliner operations, Source mode sync, dirty-buffer invariant & link activation
    using var w1Vm = BrulionViewModel.CreateInMemory(BrulionPlatform.Windows);
    _ = w1Vm.CreateVault("/wave1-winui3");
    _ = w1Vm.CreatePage("Projekty/Gdańsk-Żółw.md", "# Gdańsk-Żółw\nTarget note content\n");
    const string outlineSeed =
        "---\nstatus: plan\n---\n" +
        "# Plan Łódź\n" +
        "- Parent item\n" +
        "  - Nested child\n" +
        "- [ ] Finish outliner [[Gdańsk-Żółw]] #łódź\n";
    _ = w1Vm.CreatePage("Plan.md", outlineSeed);
    Require(!w1Vm.IsEditorDirty, "Newly created note must start clean");

    // Switch to Outliner mode and back — zero data loss
    w1Vm.ToggleOutlinerMode();
    Require(w1Vm.IsOutlinerMode && w1Vm.FocusTargetAutomationId == "outliner.list", "Outliner toggle failed");
    Require(w1Vm.EditorContent == outlineSeed && !w1Vm.IsEditorDirty, "Mode switch must preserve clean buffer");

    // Fold heading / parent hides children from VisibleOutlineBlocks
    int totalBlocks = w1Vm.OutlineBlocks.Count;
    int parentIdx = w1Vm.OutlineBlocks.ToList().FindIndex(b => b.Content == "Parent item");
    Require(parentIdx >= 0 && w1Vm.ToggleBlockFold(parentIdx), "Parent bullet must be foldable");
    Require(w1Vm.VisibleOutlineBlocks.Count < totalBlocks, "Folding parent must hide nested child");
    Require(w1Vm.ToggleBlockFold(parentIdx) && w1Vm.VisibleOutlineBlocks.Count == totalBlocks, "Unfolding parent must restore children");

    // Toggle task checkbox -> marks dirty & persists to backend
    int taskIdx = w1Vm.OutlineBlocks.ToList().FindIndex(b => b.Kind == BrulionBlockKind.Task);
    Require(taskIdx >= 0 && w1Vm.ToggleOutlineTask(taskIdx, persistNow: false), "ToggleOutlineTask failed");
    Require(w1Vm.IsEditorDirty && w1Vm.EditorContent.Contains("- [x] Finish outliner", StringComparison.Ordinal), "Task toggle must update buffer and mark dirty");
    // Source mode stays synced
    w1Vm.SetOutlinerMode(false);
    Require(!w1Vm.IsOutlinerMode && w1Vm.IsEditorDirty && w1Vm.EditorContent.Contains("- [x] Finish outliner", StringComparison.Ordinal), "Dirty state lost switching back to Source");
    w1Vm.SetOutlinerMode(true);
    _ = w1Vm.SaveActivePage();
    Require(!w1Vm.IsEditorDirty, "SaveActivePage must clear dirty flag");
    string reloadedPlan = w1Vm.CallRawRpc("page.read", "{\"pageId\":\"Plan.md\"}").Json;
    Require(reloadedPlan.Contains("- [x] Finish outliner", StringComparison.Ordinal), "Toggled task did not persist via page.write");

    // Indent / outdent / move up / move down / edit / insert / delete
    Require(w1Vm.IndentOutlineBlock(taskIdx), "IndentOutlineBlock failed");
    Require(w1Vm.OutlineBlocks[taskIdx].IndentLevel == 1, "Task indent level did not increment");
    Require(w1Vm.OutdentOutlineBlock(taskIdx), "OutdentOutlineBlock failed");
    Require(w1Vm.OutlineBlocks[taskIdx].IndentLevel == 0, "Task indent level did not decrement");
    Require(!w1Vm.MoveOutlineBlockUp(0), "Frontmatter must stay anchored at index 0");
    Require(!w1Vm.MoveOutlineBlockDown(0), "Frontmatter must not swap downward");
    Require(w1Vm.EditOutlineBlock(taskIdx, "Updated Łódź ąćęłńóśźż [[Gdańsk-Żółw]] #łódź"), "EditOutlineBlock failed");
    Require(w1Vm.EditorContent.Contains("Updated Łódź ąćęłńóśźż", StringComparison.Ordinal), "Polish diacritics lost in EditOutlineBlock");
    Require(w1Vm.InsertOutlineBlockAfter(taskIdx, "Inserted bullet", BrulionBlockKind.Bullet), "InsertOutlineBlockAfter failed");
    Require(w1Vm.EditorContent.Contains("- Inserted bullet", StringComparison.Ordinal), "Inserted bullet missing from buffer");
    Require(w1Vm.MoveOutlineBlockUp(taskIdx + 1), "MoveOutlineBlockUp failed");
    Require(w1Vm.MoveOutlineBlockDown(taskIdx), "MoveOutlineBlockDown failed");
    Require(w1Vm.DeleteOutlineBlock(taskIdx + 1), "DeleteOutlineBlock failed");
    Require(!w1Vm.EditorContent.Contains("- Inserted bullet", StringComparison.Ordinal), "Deleted bullet still in buffer");
    _ = w1Vm.SaveActivePage();

    // Clickable wikilink traversal jail & resolution + tag activation
    BrulionRpcResponse badLink = w1Vm.ActivateWikilink("../etc/passwd");
    Require(!badLink.IsOk && badLink.Json.Contains("invalid_wikilink", StringComparison.Ordinal), "Traversal wikilink must fail closed");
    BrulionRpcResponse goodLink = w1Vm.ActivateWikilink("Gdańsk-Żółw");
    Require(goodLink.IsOk && w1Vm.ActivePageId == "Projekty/Gdańsk-Żółw.md", $"Expected wikilink navigation to Projekty/Gdańsk-Żółw.md, got '{w1Vm.ActivePageId}'");
    BrulionRpcResponse tagNav = w1Vm.ActivateTag("#łódź");
    Require(tagNav.IsOk && w1Vm.ActiveDestinationKind == BrulionDestinationKind.Search && w1Vm.SearchQuery == "#łódź", "Tag activation must switch to Search filtered by #łódź");

    // 18d. Editable Bases table (load, add row, edit cell, formula guard, delete row, filter/sort, save + honest error surfacing)
    _ = w1Vm.CreatePage("Zadania/Alpha.md", "---\nstatus: todo\nowner: Anna\n---\n# Alpha\n");
    _ = w1Vm.CreatePage("Zadania/Beta.md", "---\nstatus: done\nowner: Jan\n---\n# Beta\n");
    const string w1BaseYaml = "views:\n  - type: table\n    name: Zestawienie\n    order:\n      - file.name\n      - status\n      - owner\n";
    BrulionRpcResponse w1BaseSave = w1Vm.Domain.SaveBase("Zestawienie.base", w1BaseYaml);
    Require(w1BaseSave.IsOk, $"Wave 1 bases.save failed: {w1BaseSave}");
    BrulionRpcResponse w1BaseLoad = w1Vm.SelectBase("Zestawienie.base");
    Require(w1BaseLoad.IsOk && w1Vm.BaseEditableRows.Count >= 2, $"Editable base load expected >= 2 rows, got {w1Vm.BaseEditableRows.Count}");

    // Filter & sort
    w1Vm.BaseFilterQuery = "Alpha";
    Require(w1Vm.BaseEditableRows.Count == 1 && w1Vm.BaseEditableRows[0].DisplayTitle.Contains("Alpha", StringComparison.OrdinalIgnoreCase), "Base filter failed");
    w1Vm.BaseFilterQuery = "";
    w1Vm.SortBaseByColumn("file.name", descending: true);
    Require(w1Vm.BaseSortColumnId == "file.name" && w1Vm.BaseSortDescending, "Base sort state failed");
    string firstDesc = w1Vm.BaseEditableRows[0].DisplayTitle;
    w1Vm.SortBaseByColumn("file.name", descending: false);
    string firstAsc = w1Vm.BaseEditableRows[0].DisplayTitle;
    Require(!string.Equals(firstDesc, firstAsc, StringComparison.Ordinal), "Ascending vs descending sort must reorder rows");

    // Edit cell & system-column guard
    int alphaIdx = w1Vm.BaseEditableRows.ToList().FindIndex(r => r.Path == "Zadania/Alpha.md");
    Require(alphaIdx >= 0, "Alpha row not found");
    Require(!w1Vm.EditBaseCell(alphaIdx, "file.name", "nope") && !string.IsNullOrWhiteSpace(w1Vm.BaseErrorMessage), "System file.* column must refuse editing honestly");
    Require(w1Vm.EditBaseCell(alphaIdx, "status", "gotowe-żółć") && w1Vm.IsBaseDirty, "EditBaseCell failed");

    // Add row + traversal guard + delete row
    Require(!w1Vm.AddBaseRow("../escape") && !string.IsNullOrWhiteSpace(w1Vm.BaseErrorMessage), "Traversal row title must fail closed");
    Require(w1Vm.AddBaseRow("Gamma-Łódź", new Dictionary<string, string> { ["status"] = "plan" }), "AddBaseRow failed");
    int gammaIdx = w1Vm.BaseEditableRows.ToList().FindIndex(r => r.DisplayTitle == "Gamma-Łódź");
    Require(gammaIdx >= 0, "Added row missing from BaseEditableRows");

    // Honest backend error surfacing when bases.save fails — MUST keep IsBaseDirty true!
    w1Vm.SaveBaseOverride = (_, _) => new BrulionRpcResponse(
        BrulionStatus.RpcError,
        "{\"code\":\"conflict\",\"error_message\":\"Remote version conflict\"}");
    BrulionRpcResponse rejectedSave = w1Vm.SaveActiveBase();
    Require(!rejectedSave.IsOk && w1Vm.IsBaseDirty && w1Vm.BaseErrorMessage.Contains("Remote version conflict", StringComparison.Ordinal),
        "Failed bases.save must preserve IsBaseDirty and surface honest error message");
    w1Vm.SaveBaseOverride = null;

    // Honest backend error surfacing when bases.saveCells fails — MUST keep IsBaseDirty true!
    w1Vm.SaveBaseCellOverride = (_, _, _) => new BrulionRpcResponse(
        BrulionStatus.RpcError,
        "{\"code\":\"io_error\",\"error_message\":\"Disk read-only\"}");
    BrulionRpcResponse rejectedCell = w1Vm.SaveActiveBase();
    Require(!rejectedCell.IsOk && w1Vm.IsBaseDirty && w1Vm.BaseErrorMessage.Contains("Disk read-only", StringComparison.Ordinal),
        "Failed bases.saveCells must preserve IsBaseDirty and surface honest error message");
    w1Vm.SaveBaseCellOverride = null;

    // Real save round-trip against live libbrulion_blood.so
    BrulionRpcResponse okBaseSave = w1Vm.SaveActiveBase();
    Require(okBaseSave.IsOk && !w1Vm.IsBaseDirty && string.IsNullOrEmpty(w1Vm.BaseErrorMessage), $"SaveActiveBase live failed: {okBaseSave} err={w1Vm.BaseErrorMessage}");
    BrulionRpcResponse gammaRead = w1Vm.CallRawRpc("page.read", "{\"pageId\":\"Gamma-Łódź.md\"}");
    Require(gammaRead.IsOk && gammaRead.Json.Contains("plan", StringComparison.Ordinal), "New base row did not persist as note");
    BrulionRpcResponse alphaRead = w1Vm.CallRawRpc("page.read", "{\"pageId\":\"Zadania/Alpha.md\"}");
    Require(alphaRead.IsOk && alphaRead.Json.Contains("gotowe-żółć", StringComparison.Ordinal), "Edited base cell did not persist Polish UTF-8");

    // Delete row marks dirty honestly and persists via cleanup.trash on SaveActiveBase
    int betaIdx = w1Vm.BaseEditableRows.ToList().FindIndex(r => r.Path == "Zadania/Beta.md");
    Require(betaIdx >= 0, "Beta row not found before delete");
    Require(w1Vm.DeleteBaseRow(betaIdx) && w1Vm.IsBaseDirty, "DeleteBaseRow must remove row and mark dirty");
    BrulionRpcResponse deleteSave = w1Vm.SaveActiveBase();
    Require(deleteSave.IsOk && !w1Vm.IsBaseDirty && !w1Vm.BaseEditableRows.Any(r => r.Path == "Zadania/Beta.md"),
        "Deleted base row must stay gone after SaveActiveBase re-evaluation");

    // 18e. Host-wired PDF page rendering (fail-closed honest errors, PNG signature validation, pagination & zoom)
    // Unattached router -> honest host_pdf_codec_required error in EN/PL/DE
    string fakePdfB64 = Convert.ToBase64String(System.Text.Encoding.ASCII.GetBytes("%PDF-1.4\n%%EOF\n"));
    _ = w1Vm.SetLocale("pl");
    BrulionRpcResponse unattachedPdf = w1Vm.RenderPdfPage("raport.pdf", page: 1, dpi: 150, pdfBase64: fakePdfB64);
    Require(!unattachedPdf.IsOk && w1Vm.PdfRenderHasError && w1Vm.PdfRenderedPage is null && w1Vm.PdfRenderErrorCode == "host_pdf_codec_required",
        $"Unattached PDF render must fail closed honestly: {unattachedPdf}");
    Require(w1Vm.PdfRenderStatusMessage.Contains("Rust FFI", StringComparison.Ordinal), "PL PDF fail-closed message missing");
    _ = w1Vm.SetLocale("en");

    // Traversal path blocked before host call
    BrulionRpcResponse badPdfPath = w1Vm.RenderPdfPage("../outside.pdf");
    Require(!badPdfPath.IsOk && w1Vm.PdfRenderErrorCode == "pdf_invalid_path" && w1Vm.PdfRenderedPage is null, "PDF path traversal must fail closed");

    // Host returns valid PNG bytes -> decoded cleanly; then host returns host_pdf_renderer_unavailable -> clears stale image!
    byte[] validPng = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D];
    string validPngB64 = Convert.ToBase64String(validPng);
    string? seenEffectKind = null;
    string? seenEffectPayload = null;
    w1Vm.HostEffectOverride = (kind, payload) =>
    {
        seenEffectKind = kind;
        seenEffectPayload = payload;
        return new BrulionRpcResponse(
            BrulionStatus.Ok,
            $"{{\"renderer\":\"pdftoppm\",\"page\":2,\"dpi\":175,\"width\":800,\"height\":1000,\"byteLen\":12,\"pngBase64\":\"{validPngB64}\"}}");
    };
    BrulionRpcResponse okRender = w1Vm.RenderPdfPage("raport.pdf", page: 2, dpi: 150, pdfBase64: fakePdfB64);
    Require(okRender.IsOk && seenEffectKind == "host_pdf_codec_required" && seenEffectPayload!.Contains("\"op\":\"pdf_render_page\"", StringComparison.Ordinal),
        "RenderPdfPage must invoke host_pdf_codec_required with op=pdf_render_page");
    Require(w1Vm.PdfRenderedPage is { IsSuccess: true, Width: 800, Height: 1000, Renderer: "pdftoppm" } && !w1Vm.PdfRenderHasError,
        "Valid PNG render response not decoded");

    // Zoom & page navigation invoke host render with updated DPI/page
    _ = w1Vm.PdfZoomIn("raport.pdf", fakePdfB64);
    Require(w1Vm.PdfDpi == 175 && seenEffectPayload!.Contains("\"dpi\":175", StringComparison.Ordinal), "PdfZoomIn did not bump DPI");
    _ = w1Vm.PdfPrevPage("raport.pdf", fakePdfB64);
    Require(w1Vm.PdfCurrentPage == 1 && seenEffectPayload!.Contains("\"page\":1", StringComparison.Ordinal), "PdfPrevPage did not decrement page");

    // Invalid/spoofed non-PNG base64 must fail closed as invalid_png_output
    w1Vm.HostEffectOverride = (_, _) => new BrulionRpcResponse(
        BrulionStatus.Ok,
        $"{{\"renderer\":\"fake\",\"page\":1,\"dpi\":150,\"width\":10,\"height\":10,\"pngBase64\":\"{Convert.ToBase64String(System.Text.Encoding.ASCII.GetBytes("NOTAPNG!"))}\"}}");
    _ = w1Vm.RenderPdfPage("raport.pdf", page: 1, dpi: 150, pdfBase64: fakePdfB64);
    Require(w1Vm.PdfRenderedPage is null && w1Vm.PdfRenderHasError && w1Vm.PdfRenderErrorCode == "invalid_png_output",
        "Spoofed non-PNG bytes must fail closed and clear stale render surface");

    // Unavailable renderer error clears any previous surface honestly
    w1Vm.HostEffectOverride = (_, _) => new BrulionRpcResponse(
        BrulionStatus.RpcError,
        "{\"code\":\"host_pdf_renderer_unavailable\",\"message\":\"Neither pdftoppm nor mutool is installed\"}");
    BrulionRpcResponse missingRenderer = w1Vm.RenderPdfPage("raport.pdf", page: 1, dpi: 150, pdfBase64: fakePdfB64);
    Require(!missingRenderer.IsOk && w1Vm.PdfRenderedPage is null && w1Vm.PdfRenderHasError && w1Vm.PdfRenderErrorCode == "host_pdf_renderer_unavailable",
        "Missing PDF renderer must fail closed honestly");
    w1Vm.HostEffectOverride = null;
}

// 18f. Wave 2 Tests: Interactive Canvas/Graph, Declarative Extension ViewTree,
//      Excalidraw DrawingBoard Tools, Code Mode Git-Diff/PTY, and App Lock Scrubbing
using (var w2Vm = BrulionViewModel.CreateInMemory())
{
    w2Vm.CreateVault("/w2-vault");
    w2Vm.CreatePage("Notatki/Gdańsk.md", "# Gdańsk — ąćęłńóśźż\nLink do [[Plan.md]]");
    w2Vm.CreatePage("Plan.md", "# Plan\nTreść planu.");

    // Seed a Canvas 1.0 board with text + file + edge
    string seedCanvas = "{\"nodes\":[{\"id\":\"n-file\",\"type\":\"file\",\"x\":20,\"y\":20,\"width\":180,\"height\":80,\"file\":\"Notatki/Gdańsk.md\"},{\"id\":\"n-text\",\"type\":\"text\",\"x\":260,\"y\":20,\"width\":180,\"height\":80,\"text\":\"Zażółć gęślą jaźń\"}],\"edges\":[{\"id\":\"e1\",\"fromNode\":\"n-file\",\"toNode\":\"n-text\",\"label\":\"powiązanie\"}]}";
    BrulionRpcResponse seedC = w2Vm.CallRawRpc("canvas.save", $"{{\"path\":\"Mapa.canvas\",\"json\":\"{BrulionViewModel.EscapeJson(seedCanvas)}\"}}");
    Require(seedC.IsOk, $"Wave 2 canvas seed failed: {seedC}");

    // 1. Interactive Canvas pan/zoom clamping, NaN rejection, reset, hit-test & node activation
    _ = w2Vm.NavigateTo(BrulionDestinationKind.Canvas);
    Require(w2Vm.SelectedCanvas is not null && w2Vm.CanvasNodes.Count == 2 && w2Vm.CanvasEdges.Count == 1,
        "Wave 2 Canvas did not load seeded nodes and edges");

    w2Vm.CanvasSetZoom(99.0);
    Require(Math.Abs(w2Vm.CanvasViewport.Zoom - BrulionViewportState.MaxZoom) < 0.0001 && w2Vm.CanvasZoomLabel == "400%",
        $"Canvas zoom must clamp to 4.0 (400%), got {w2Vm.CanvasViewport.Zoom}");
    w2Vm.CanvasSetZoom(0.01);
    Require(Math.Abs(w2Vm.CanvasViewport.Zoom - BrulionViewportState.MinZoom) < 0.0001 && w2Vm.CanvasZoomLabel == "25%",
        $"Canvas zoom must clamp to 0.25 (25%), got {w2Vm.CanvasViewport.Zoom}");
    w2Vm.CanvasSetZoom(double.NaN);
    Require(Math.Abs(w2Vm.CanvasViewport.Zoom - BrulionViewportState.MinZoom) < 0.0001,
        "Canvas zoom must ignore NaN");
    w2Vm.CanvasPanBy(50.0, -30.0);
    Require(Math.Abs(w2Vm.CanvasViewport.PanX - 50.0) < 0.0001 && Math.Abs(w2Vm.CanvasViewport.PanY - (-30.0)) < 0.0001,
        "CanvasPanBy failed");
    w2Vm.CanvasResetViewport();
    Require(w2Vm.CanvasViewport.PanX == 0.0 && w2Vm.CanvasViewport.PanY == 0.0 && w2Vm.CanvasViewport.Zoom == 1.0,
        "CanvasResetViewport failed");

    BrulionCanvasNodeModel? hit = w2Vm.HitTestAndSelectCanvasNode(50.0, 40.0);
    Require(hit is { Id: "n-file" } && w2Vm.SelectedCanvasNodeId == "n-file",
        $"Canvas hit-test expected n-file, got {hit?.Id ?? "null"}");

    // Activating file node navigates inside vault jail
    BrulionRpcResponse actFile = w2Vm.ActivateCanvasNode("n-file");
    Require(actFile.IsOk && w2Vm.ActiveDestinationKind == BrulionDestinationKind.Page && w2Vm.ActivePageId == "Notatki/Gdańsk.md",
        $"Activating canvas file node must open Notatki/Gdańsk.md, got dest={w2Vm.ActiveDestinationKind} page={w2Vm.ActivePageId}");

    // Unsafe traversal file node & javascript: link node MUST be blocked!
    _ = w2Vm.NavigateTo(BrulionDestinationKind.Canvas);
    Require(!w2Vm.AddCanvasNode("file", "../outside.md", 0, 0), "Canvas AddCanvasNode must reject path traversal");
    Require(!w2Vm.AddCanvasNode("link", "javascript:alert(1)", 0, 0), "Canvas AddCanvasNode must reject javascript: URL");

    // Add, move, delete (incident edge removed cleanly), failed save keeps dirty, live save persists
    Require(w2Vm.AddCanvasNode("text", "Nowa karta łódź", 100, 140), "AddCanvasNode failed");
    string addedId = w2Vm.SelectedCanvasNodeId;
    Require(w2Vm.IsCanvasDirty && w2Vm.MoveCanvasNode(addedId, 160, 190), "MoveCanvasNode failed");
    Require(w2Vm.SelectedCanvasNode is { X: 160, Y: 190 }, "Moved canvas node coordinates mismatch");
    Require(w2Vm.DeleteCanvasNode("n-text") && w2Vm.CanvasEdges.Count == 0,
        "Deleting a canvas node must also drop incident edges so JSON Canvas stays valid");

    // Failed canvas.save MUST preserve IsCanvasDirty and surface honest localized error
    _ = w2Vm.SetLocale("pl");
    w2Vm.SaveCanvasOverride = (_, _) => new BrulionRpcResponse(BrulionStatus.RpcError, "{\"code\":\"io_error\",\"error_message\":\"Brak miejsca na dysku\"}");
    BrulionRpcResponse failedCanvasSave = w2Vm.SaveActiveCanvas();
    Require(!failedCanvasSave.IsOk && w2Vm.IsCanvasDirty && w2Vm.CanvasErrorMessage.Contains("Brak miejsca na dysku", StringComparison.Ordinal),
        $"Failed canvas.save must preserve dirty flag and error message: dirty={w2Vm.IsCanvasDirty} err={w2Vm.CanvasErrorMessage}");
    w2Vm.SaveCanvasOverride = null;
    _ = w2Vm.SetLocale("en");

    // Live canvas.save round-trip against libbrulion_blood.so preserving Polish UTF-8
    BrulionRpcResponse okCanvasSave = w2Vm.SaveActiveCanvas();
    Require(okCanvasSave.IsOk && !w2Vm.IsCanvasDirty && string.IsNullOrEmpty(w2Vm.CanvasErrorMessage),
        $"Live canvas.save failed: {okCanvasSave} err={w2Vm.CanvasErrorMessage}");
    BrulionRpcResponse reReadCanvas = w2Vm.SelectCanvas("Mapa.canvas");
    Require(reReadCanvas.IsOk && w2Vm.CanvasNodes.Any(n => n.Label == "Nowa karta łódź") && !w2Vm.CanvasNodes.Any(n => n.Id == "n-text"),
        "Canvas round-trip did not persist Polish UTF-8 node and deletion");

    // Graph pan/zoom clamping, deterministic layout hit-testing, and vault-jail node activation
    _ = w2Vm.NavigateTo(BrulionDestinationKind.Graph);
    Require(w2Vm.GraphLayoutNodes.Count >= 2, $"Expected >=2 graph layout nodes, got {w2Vm.GraphLayoutNodes.Count}");
    w2Vm.GraphSetZoom(10.0);
    Require(Math.Abs(w2Vm.GraphViewport.Zoom - 4.0) < 0.0001, "Graph zoom must clamp to 4.0");
    w2Vm.GraphSetZoom(0.05);
    Require(Math.Abs(w2Vm.GraphViewport.Zoom - 0.25) < 0.0001, "Graph zoom must clamp to 0.25");
    w2Vm.GraphResetViewport();
    BrulionGraphLayoutNode gFirst = w2Vm.GraphLayoutNodes[0];
    BrulionGraphLayoutNode? gHit = w2Vm.HitTestAndSelectGraphNode(gFirst.X, gFirst.Y);
    Require(gHit is not null && gHit.Id == gFirst.Id, "Graph hit-test missed layout node center");
    BrulionRpcResponse badGraphNav = w2Vm.ActivateGraphNode("../../etc/passwd");
    Require(!badGraphNav.IsOk && badGraphNav.Json.Contains("invalid_path", StringComparison.Ordinal),
        "Graph node activation must reject path traversal");
    BrulionRpcResponse okGraphNav = w2Vm.ActivateGraphNode("Notatki/Gdańsk.md");
    Require(okGraphNav.IsOk && w2Vm.ActivePageId == "Notatki/Gdańsk.md",
        "Graph node activation must open target page");

    // 2. Declarative Extension ViewTree Renderer (bounded depth, all node kinds, live RPC dispatch)
    string richViewTree = "{\"type\":\"col\",\"title\":\"Panel testowy ąćę\",\"children\":[{\"type\":\"heading\",\"text\":\"Nagłówek\"},{\"type\":\"badge\",\"text\":\"Seria\",\"value\":\"7d\"},{\"type\":\"divider\"},{\"type\":\"input\",\"id\":\"inp1\",\"title\":\"Filtr\",\"placeholder\":\"Szukaj…\",\"value\":\"łódź\"},{\"type\":\"toggle\",\"id\":\"tog1\",\"text\":\"Aktywne\",\"checked\":true},{\"type\":\"button\",\"id\":\"btn1\",\"text\":\"Odśwież\",\"action\":\"nawyki.summary\"},{\"type\":\"link\",\"id\":\"lnk1\",\"text\":\"Otwórz Gdańsk\",\"target\":\"Notatki/Gdańsk.md\"},{\"type\":\"card\",\"title\":\"Karta\",\"children\":[{\"type\":\"list\",\"items\":[\"Pozycja 1\",\"Pozycja 2\"]}]},{\"type\":\"row\",\"children\":[{\"type\":\"text\",\"text\":\"Stopka\"}]}]}";
    BrulionViewTreeDecodeResult richDecoded = w2Vm.LoadExtensionViewTreeJson(richViewTree, "nawyki", "overview");
    Require(richDecoded.IsOk && richDecoded.FlatNodes.Count >= 10 && w2Vm.ExtensionViewNodes.Count >= 10,
        $"Rich ViewTree decode failed: ok={richDecoded.IsOk} count={richDecoded.FlatNodes.Count} err={richDecoded.ErrorMessage}");
    Require(w2Vm.ExtensionViewInputs["inp1"] == "łódź" && w2Vm.ExtensionViewToggles["tog1"],
        "Extension ViewTree initial input/toggle state not preserved");

    // Bounded recursion depth MUST reject deeply nested hostile JSON (depth 20 > MaxDepth 16)
    string deepOpen = string.Concat(Enumerable.Repeat("{\"type\":\"col\",\"children\":[", 20));
    string deepClose = string.Concat(Enumerable.Repeat("]}", 20));
    string hostileDeepJson = $"{deepOpen}{{\"type\":\"text\",\"text\":\"boom\"}}{deepClose}";
    BrulionViewTreeDecodeResult deepRes = w2Vm.LoadExtensionViewTreeJson(hostileDeepJson, "evil", "deep");
    Require(!deepRes.IsOk && deepRes.ErrorCode == "view_tree_max_depth_exceeded" && w2Vm.ExtensionViewNodes.Count == 0,
        $"Deeply nested ViewTree MUST fail closed with view_tree_max_depth_exceeded: {deepRes.ErrorCode}");

    // Unsafe javascript: link in ViewTree MUST be rejected!
    string unsafeLinkTree = "{\"type\":\"col\",\"children\":[{\"type\":\"link\",\"text\":\"bad\",\"target\":\"javascript:alert(1)\"}]}";
    BrulionViewTreeDecodeResult unsafeRes = w2Vm.LoadExtensionViewTreeJson(unsafeLinkTree, "evil", "xss");
    Require(!unsafeRes.IsOk && unsafeRes.ErrorCode == "view_tree_unsafe_link",
        $"Unsafe ViewTree link must be rejected: {unsafeRes.ErrorCode}");

    // Safe page link navigation + vault-jail rejection
    Require(!w2Vm.ActivateExtensionViewLink("../secret.md").IsOk, "Extension link must enforce vault jail");
    BrulionRpcResponse extPageNav = w2Vm.ActivateExtensionViewLink("Notatki/Gdańsk.md");
    Require(extPageNav.IsOk && w2Vm.ActivePageId == "Notatki/Gdańsk.md", "Safe extension page link failed to navigate");

    // Live Blood extensions.sandboxRenderView & extensions.runCommand
    BrulionRpcResponse liveExtView = w2Vm.RenderExtensionView("nawyki", "overview");
    Require(liveExtView.IsOk && w2Vm.ExtensionViewNodes.Count >= 1 && string.IsNullOrEmpty(w2Vm.ExtensionViewErrorMessage),
        $"Live extensions.sandboxRenderView failed: {liveExtView} err={w2Vm.ExtensionViewErrorMessage}");
    BrulionRpcResponse liveExtCmd = w2Vm.InvokeExtensionViewAction("nawyki", "nawyki.summary");
    Require(liveExtCmd.IsOk, $"Live extensions.runCommand failed: {liveExtCmd}");
    BrulionRpcResponse missingExtCmd = w2Vm.InvokeExtensionViewAction("nawyki", "no.such.command");
    Require(!missingExtCmd.IsOk && !string.IsNullOrEmpty(w2Vm.ExtensionViewErrorMessage),
        "Unknown extension command must fail honestly");

    // 3. Excalidraw-Compatible Vector DrawingBoard Tools & Lossless Polish UTF-8 Round-Trip
    BrulionDrawingDocument draw = w2Vm.DrawingBoard;
    draw.Reset(BrulionThemeTokens.Nocny2BgPane);
    draw.StrokeColor = BrulionDrawingPalette.Nocny2Swatches[1];
    draw.FillColor = BrulionDrawingPalette.FillSwatches[2];
    BrulionDrawingElement penEl = draw.AddFreehandStroke([new(10, 10), new(25, 30), new(40, 20)]);
    BrulionDrawingElement rectEl = draw.AddRect(60, 40, 120, 70);
    BrulionDrawingElement ellEl = draw.AddEllipse(200, 50, 90, 60);
    BrulionDrawingElement arrEl = draw.AddArrow(10, 120, 140, 160);
    BrulionDrawingElement txtEl = draw.AddText(30, 200, "Zażółć gęślą jaźń ąćęłńóśźż");
    Require(draw.Elements.Count == 5 && draw.IsDirty && draw.CanUndo, "DrawingBoard tool creation failed");

    // Select, move, undo, redo, delete
    Require(draw.SelectElementAt(70, 50)?.Id == rectEl.Id, "SelectElementAt missed rectangle");
    Require(draw.MoveSelected(15, 25), "MoveSelected failed");
    Require(draw.SelectedElement is { X: 75, Y: 65 }, "Rectangle did not move by (15, 25)");
    Require(draw.Undo() && draw.SelectedElement is { X: 60, Y: 40 }, "Undo did not revert move");
    Require(draw.Redo() && draw.SelectedElement is { X: 75, Y: 65 }, "Redo did not reapply move");
    Require(draw.DeleteSelected() && draw.Elements.Count == 4, "DeleteSelected failed");
    Require(draw.Undo() && draw.Elements.Count == 5, "Undo did not restore deleted rectangle");
    Require(penEl.Id.Length > 0 && ellEl.Id.Length > 0 && arrEl.Id.Length > 0 && txtEl.Id.Length > 0, "Expected non-empty drawing element IDs");

    // Excalidraw v2 round-trip + Polish UTF-8 preservation
    string excalidrawJson = draw.SerializeExcalidrawJson();
    Require(excalidrawJson.Contains("Zażółć gęślą jaźń ąćęłńóśźż", StringComparison.Ordinal)
        && excalidrawJson.Contains("\"type\":\"excalidraw\"", StringComparison.Ordinal),
        "Excalidraw export missing Polish UTF-8 or header");
    var imported = new BrulionDrawingDocument();
    (bool impOk, string impErr) = imported.LoadFromJson(excalidrawJson);
    Require(impOk && imported.Elements.Count == 5 && imported.Elements.Any(e => e.Text == "Zażółć gęślą jaźń ąćęłńóśźż"),
        $"Excalidraw reload failed: ok={impOk} err={impErr} count={imported.Elements.Count}");

    // Live Blood drawing.save & drawing.importExcalidraw validation
    BrulionRpcResponse drawSaveResp = w2Vm.SaveDrawingBoard("Szkic.drawing.json");
    Require(drawSaveResp.IsOk && !draw.IsDirty, $"Live drawing.save failed: {drawSaveResp}");
    BrulionRpcResponse impExResp = w2Vm.Auxiliary.ImportExcalidraw(excalidrawJson);
    Require(impExResp.IsOk, $"Live drawing.importExcalidraw failed: {impExResp}");

    // 4. Code Mode Git-Diff Parser + Host-Wired PTY Panel (fail-closed)
    string sampleDiff = string.Join("\n",
    [
        "diff --git a/src/witaj.rs b/src/witaj.rs",
        "index 1111111..2222222 100644",
        "--- a/src/witaj.rs",
        "+++ b/src/witaj.rs",
        "@@ -1,3 +1,4 @@ fn main()",
        " fn main() {",
        "-    println!(\"stary\");",
        "+    println!(\"Zażółć gęślą jaźń\");",
        "+    println!(\"nowy\");",
        " }",
        "diff --git a/docs/nowy.md b/docs/nowy.md",
        "new file mode 100644",
        "--- /dev/null",
        "+++ b/docs/nowy.md",
        "@@ -0,0 +1 @@",
        "+# Łódź",
    ]);
    w2Vm.LoadCodeDiff(sampleDiff);
    Require(w2Vm.CodeDiffFiles.Count == 2, $"Expected 2 diff files, got {w2Vm.CodeDiffFiles.Count}");
    Require(w2Vm.CodeDiffFiles[0] is { DisplayPath: "src/witaj.rs", Additions: 2, Deletions: 1 },
        "First diff file stats mismatch");
    Require(w2Vm.CodeDiffLines.Any(l => l.Kind == BrulionDiffLineKind.Added && l.NewLine == 2 && l.Text.Contains("Zażółć gęślą jaźń", StringComparison.Ordinal)),
        "Diff parser lost Polish UTF-8 added line or line number");
    w2Vm.SelectCodeDiffFile("docs/nowy.md");
    Require(w2Vm.SelectedCodeDiffFile?.Status == "added" && w2Vm.CodeDiffLines.Any(l => l.Text == "# Łódź"),
        "Diff file switcher failed");

    // Empty diff honest status
    w2Vm.LoadCodeDiff("");
    Require(w2Vm.CodeDiffFiles.Count == 0 && w2Vm.CodeDiffLines.Count == 0 && !string.IsNullOrEmpty(w2Vm.CodeDiffStatusMessage),
        "Empty git diff must report honest empty state");
    w2Vm.LoadCodeDiff(sampleDiff);

    // Unattached PTY MUST fail closed honestly with localized EN/PL/DE host_pty_required message
    _ = w2Vm.SetLocale("pl");
    BrulionRpcResponse ptyUnattachedPl = w2Vm.OpenPtySession(80, 24, "/w2-vault");
    Require(!ptyUnattachedPl.IsOk && w2Vm.PtyHasError && w2Vm.PtyState == BrulionPtySessionState.Unavailable
        && w2Vm.PtyErrorMessage.Contains("host_pty_required", StringComparison.Ordinal)
        && w2Vm.PtyErrorMessage.Contains("Rust FFI", StringComparison.Ordinal),
        $"Unattached PTY open (PL) must fail closed honestly: {ptyUnattachedPl} msg={w2Vm.PtyErrorMessage}");
    _ = w2Vm.SetLocale("de");
    BrulionRpcResponse ptyUnattachedDe = w2Vm.OpenPtySession(80, 24, "/w2-vault");
    Require(!ptyUnattachedDe.IsOk && w2Vm.PtyErrorMessage.Contains("Hostlaufzeit", StringComparison.Ordinal),
        $"Unattached PTY open (DE) missing localized error: {w2Vm.PtyErrorMessage}");
    _ = w2Vm.SetLocale("en");

    // Strict contract host-effect PTY spawn/write/read/resize/kill round-trip (rejects obsolete pty_open/pty_close!)
    var seenPtyPayloads = new List<string>();
    bool simulateExitedOnNextRead = false;
    w2Vm.HostEffectOverride = (kind, payload) =>
    {
        Require(kind == "host_pty_required", $"Unexpected PTY host effect kind: {kind}");
        seenPtyPayloads.Add(payload);
        if (payload.Contains("\"op\":\"pty_spawn\"", StringComparison.Ordinal))
            return new BrulionRpcResponse(BrulionStatus.Ok, "{\"ok\":true,\"sessionId\":\"pty-42\",\"running\":true}");
        if (payload.Contains("\"op\":\"pty_write\"", StringComparison.Ordinal))
            return new BrulionRpcResponse(BrulionStatus.Ok, "{\"ok\":true,\"sessionId\":\"pty-42\",\"bytesWritten\":8}");
        if (payload.Contains("\"op\":\"pty_read\"", StringComparison.Ordinal))
        {
            if (simulateExitedOnNextRead)
            {
                return new BrulionRpcResponse(
                    BrulionStatus.Ok,
                    "{\"ok\":true,\"sessionId\":\"pty-42\",\"lines\":[\"witaj-łódź ąćęłńóśźż\",\"koniec\"],\"text\":\"witaj-łódź ąćęłńóśźż\\nkoniec\",\"exited\":true,\"running\":false,\"exitCode\":0}");
            }
            return new BrulionRpcResponse(
                BrulionStatus.Ok,
                "{\"ok\":true,\"sessionId\":\"pty-42\",\"lines\":[\"witaj-łódź ąćęłńóśźż\",\"\"],\"text\":\"witaj-łódź ąćęłńóśźż\\n\",\"running\":true}");
        }
        if (payload.Contains("\"op\":\"pty_resize\"", StringComparison.Ordinal))
            return new BrulionRpcResponse(BrulionStatus.Ok, "{\"ok\":true,\"sessionId\":\"pty-42\",\"cols\":120,\"rows\":36,\"ptyResized\":true}");
        if (payload.Contains("\"op\":\"pty_kill\"", StringComparison.Ordinal))
            return new BrulionRpcResponse(BrulionStatus.Ok, "{\"ok\":true,\"sessionId\":\"pty-42\",\"killed\":true}");
        return new BrulionRpcResponse(
            BrulionStatus.RpcError,
            "{\"code\":\"unsupported_pty_op\",\"message\":\"Unsupported PTY op\"}");
    };
    Require(w2Vm.OpenPtySession(100, 30, "/w2-vault").IsOk && w2Vm.PtyIsOpen && w2Vm.PtySessionId == "pty-42",
        "PTY spawn via host effect failed");
    Require(seenPtyPayloads.Any(p => p.Contains("\"op\":\"pty_spawn\"", StringComparison.Ordinal)), "OpenPtySession must send op=pty_spawn");
    Require(seenPtyPayloads.Any(p => p.Contains("\"op\":\"pty_read\"", StringComparison.Ordinal)), "OpenPtySession must auto-read initial PTY output");
    Require(w2Vm.SendPtyInput("echo hi\n").IsOk && w2Vm.PtyOutputLines.Any(l => l.Text == "witaj-łódź ąćęłńóśźż"),
        "PTY write + auto-read output failed");
    Require(w2Vm.ReadCodePty(100).IsOk && w2Vm.PtyOutputLines.Count == 1,
        "Repeated ReadCodePty must replace screen snapshot without duplicating lines");
    Require(w2Vm.ResizePtySession(120, 36).IsOk && w2Vm.PtyCols == 120 && w2Vm.PtyRows == 36,
        "PTY resize failed");
    Require(seenPtyPayloads.Last().Contains("\"cols\":120", StringComparison.Ordinal), "PTY resize payload missing cols");
    Require(w2Vm.ClosePtySession().IsOk && !w2Vm.PtyIsOpen, "PTY close via pty_kill failed");
    Require(seenPtyPayloads.Last().Contains("\"op\":\"pty_kill\"", StringComparison.Ordinal), "ClosePtySession must send op=pty_kill");

    // Verify exited:true transitions state honestly and populates localized status
    Require(w2Vm.OpenPtySession(80, 24).IsOk && w2Vm.PtyIsOpen, "PTY re-open before exit check failed");
    simulateExitedOnNextRead = true;
    Require(w2Vm.ReadCodePty(50).IsOk && !w2Vm.PtyIsOpen && w2Vm.PtyState == BrulionPtySessionState.Closed
        && w2Vm.PtyStatusMessage.Contains("exited", StringComparison.OrdinalIgnoreCase),
        $"ReadCodePty must handle exited=true honestly: state={w2Vm.PtyState} status={w2Vm.PtyStatusMessage}");
    simulateExitedOnNextRead = false;

    // Re-open so App Lock scrubbing check verifies clearing active session + output + input
    Require(w2Vm.OpenPtySession(80, 24).IsOk && w2Vm.PtyIsOpen && w2Vm.PtyOutputLines.Count > 0,
        "PTY open before App Lock scrub check failed");

    // 5. Standalone LockApp must fail closed; App Lock scrub MUST clear all Wave 2 sensitive state
    w2Vm.PtyInputText = "secret-token";
    Require(w2Vm.LockApp().IsDelegatedToRustFfi && !w2Vm.IsAppLocked,
        "Standalone LockApp must remain fail-closed when Rust FFI is unattached");
    w2Vm.ScrubTypedDomainStateForTest();
    Require(w2Vm.PtyOutputLines.Count == 0 && !w2Vm.PtyIsOpen && string.IsNullOrEmpty(w2Vm.PtySessionId) && string.IsNullOrEmpty(w2Vm.PtyInputText),
        "App Lock must scrub PTY output buffer, session ID, and input text");
    Require(w2Vm.CodeDiffFiles.Count == 0 && w2Vm.CodeDiffLines.Count == 0 && w2Vm.SelectedCodeDiffFile is null,
        "App Lock must scrub git diff state");
    Require(w2Vm.ExtensionViewNodes.Count == 0 && w2Vm.ExtensionViewInputs.Count == 0 && w2Vm.ExtensionViewToggles.Count == 0,
        "App Lock must scrub Extension ViewTree state");
    Require(w2Vm.CanvasNodes.Count == 0 && w2Vm.CanvasEdges.Count == 0 && !w2Vm.IsCanvasDirty && w2Vm.GraphLayoutNodes.Count == 0,
        "App Lock must scrub Canvas and Graph state");
    Require(w2Vm.DrawingBoard.Elements.Count == 0 && !w2Vm.DrawingBoard.CanUndo && !w2Vm.DrawingBoard.CanRedo,
        "App Lock must scrub DrawingBoard elements and undo/redo history");
    w2Vm.HostEffectOverride = null;
}

// 19. Double-dispose safety & post-dispose guard on BrulionSession
n3.Dispose();
n3.Dispose();
bool threwDisposed = false;
try
{
    _ = n3.UiState();
}
catch (ObjectDisposedException)
{
    threwDisposed = true;
}
Require(threwDisposed, "Disposed BrulionSession must throw ObjectDisposedException");

vm.Dispose();
vm.Dispose();

Console.WriteLine(
    $"PASS: Brulion.Shell.Tests (.NET 10 P/Invoke live check: abi={abi} version={version} " +
    $"dests={BrulionRegistries.Destinations.Count} aux={BrulionRegistries.AuxiliaryViews.Count} " +
    $"settings={BrulionRegistries.SettingsSections.Count} rev={vm.PersistenceRev} " +
    $"eventsBytes={eventsJson.Length} cryptoTcb=delegate_rust_ffi " +
    $"rustFfiRoundTrip={(rustRoundTripVerified ? "LIVE_OK" : "skipped_unset")} " +
    $"hostEffectRoundTrip={(hostEffectRoundTripVerified ? "LIVE_OK" : "skipped_unset")} " +
    $"diskPersistence=OK hostCall=host_tls_required+host_runtime_required i18n='23 zadania' trayLockRedacted=true wave1=OK wave2=OK)");
