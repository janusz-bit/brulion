using System;
using System.Collections.Generic;
using System.Linq;
using System.Text.Json;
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
    BrulionRegistries.Shortcuts.Count == 5,
    "Expected 5 canonical keyboard accelerators (Ctrl+K, Ctrl+N, Ctrl+S, Ctrl+Shift+F, F11)");

// 3. Live ViewModel + Polish UTF-8 round-trips + CRUD
using var vm = BrulionViewModel.CreateInMemory(BrulionPlatform.Windows);
const string polishNotePath = "Projekty/Łódź-Zażółć.md";
const string polishContent = "# Zażółć gęślą jaźń\n- [ ] Zweryfikować mostek P/Invoke ąćęłńóśźż\n";

string vc = vm.CreateVault("/notatki-łódź-winui3");
Require(vc.Contains("\"open\":true", StringComparison.Ordinal), $"vault.create failed: {vc}");

string pc = vm.CreatePage(polishNotePath, polishContent);
Require(pc.Contains("Łódź-Zażółć.md", StringComparison.Ordinal), $"page.create failed: {pc}");
Require(vm.TreeJson.Contains("Łódź-Zażółć.md", StringComparison.Ordinal), "tree.list missing Polish page");

string pr = vm.ReadPage(polishNotePath);
Require(pr.Contains("ąćęłńóśźż", StringComparison.Ordinal), $"page.read lost Polish UTF-8: {pr}");

string sq = vm.Search("Zażółć");
Require(sq.Contains("Łódź-Zażółć.md", StringComparison.Ordinal), $"search.query missed Polish page: {sq}");

vm.EditorContent = polishContent + "\nDodatkowa linia: ćma, źrebię, łąka.";
string saved = vm.SaveActivePage();
Require(saved.Contains("Łódź-Zażółć.md", StringComparison.Ordinal), $"SaveActivePage failed: {saved}");

string tt = vm.ToggleTask(polishNotePath, 1);
Require(tt.Contains("\"completed\":true", StringComparison.Ordinal), $"tasks.toggle did not complete task: {tt}");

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
Require(vm.SetLocale("de").IsOk && vm.GetDestinationLabel(BrulionDestinationKind.Journal) == "Tagebuch", "DE SetLocale failed");
Require(vm.SetLocale("en").IsOk && vm.GetDestinationLabel(BrulionDestinationKind.Journal) == "Journal", "EN SetLocale failed");

// 9. Theme tokens (Nocny 2 <-> Papier 2) & Focus Mode
Require(vm.SurfaceBackgroundHex == BrulionThemeTokens.Nocny2Bg && vm.AccentHex == BrulionThemeTokens.Nocny2Accent, "Default theme must be Nocny 2");
vm.IsDarkTheme = false;
Require(vm.SurfaceBackgroundHex == BrulionThemeTokens.Papier2Bg && vm.AccentHex == BrulionThemeTokens.Papier2Accent && vm.ThemeName == "Papier 2", "Light theme must be Papier 2");
vm.IsDarkTheme = true;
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

// 14. Fail-closed Rust Crypto TCB verification
BrulionRpcResponse enc = vm.CallRawRpc("encryption.status", "{}");
BrulionRpcResponse lck = vm.CallRawRpc("lock.status", "{}");
Require(enc.IsDelegatedToRustFfi, $"encryption.status must fail closed with delegate_rust_ffi: {enc}");
Require(lck.IsDelegatedToRustFfi, $"lock.status must fail closed with delegate_rust_ffi: {lck}");
Require(vm.VerifyCryptoTcb() && vm.CryptoTcbVerified, "VerifyCryptoTcb() must pass for encryption.* & lock.*");

// 15. Two-phase event polling & monotonic persistence revision
string eventsJson = vm.PollEvents();
Require(eventsJson.StartsWith("[", StringComparison.Ordinal), $"pollEvents must return JSON array: {eventsJson}");
Require(vm.PersistenceRev >= 1UL, $"Expected persistenceRev >= 1, got {vm.PersistenceRev}");
using (JsonDocument _ = JsonDocument.Parse(eventsJson)) { }

// 16. Double-dispose safety & post-dispose guard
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
    $"hostCall=host_tls_required+host_runtime_required i18n='23 zadania' trayLockRedacted=true)");
