using System;
using System.Collections.Generic;
using System.IO;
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
}
finally
{
    if (Directory.Exists(tempRoot))
    {
        Directory.Delete(tempRoot, recursive: true);
    }
}

// 15. Fail-closed Rust Crypto TCB verification on raw Blood
BrulionRpcResponse enc = vm.CallRawRpc("encryption.status", "{}");
BrulionRpcResponse lck = vm.CallRawRpc("lock.status", "{}");
Require(enc.IsDelegatedToRustFfi, $"encryption.status must fail closed with delegate_rust_ffi: {enc}");
Require(lck.IsDelegatedToRustFfi, $"lock.status must fail closed with delegate_rust_ffi: {lck}");
Require(vm.VerifyCryptoTcb() && vm.CryptoTcbVerified, "VerifyCryptoTcb() must pass for encryption.* & lock.*");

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

    // App Lock PIN round-trip via audited Rust FFI
    BrulionRpcResponse cfgLock = rustRouter.RouteCryptoRpc(
        "lock.configure",
        "{\"newPassphrase\":\"7391\",\"idleTimeoutMinutes\":5}");
    Require(cfgLock.IsOk, $"Rust lock.configure failed: {cfgLock}");
    BrulionRpcResponse doLock = rustRouter.RouteCryptoRpc("lock.lock", "{}");
    Require(doLock.IsOk && doLock.Json.Contains("\"locked\":true", StringComparison.Ordinal), $"Rust lock.lock failed: {doLock}");
    BrulionRpcResponse badPin = rustRouter.RouteCryptoRpc("lock.unlock", "{\"passphrase\":\"0000\"}");
    Require(badPin.IsOk && badPin.Json.Contains("\"unlocked\":false", StringComparison.Ordinal), $"Wrong PIN must not unlock: {badPin}");
    BrulionRpcResponse goodPin = rustRouter.RouteCryptoRpc("lock.unlock", "{\"passphrase\":\"7391\"}");
    Require(goodPin.IsOk && goodPin.Json.Contains("\"unlocked\":true", StringComparison.Ordinal), $"Right PIN failed unlock: {goodPin}");

    // Verify ViewModel banner reports attached Rust FFI + HostEffects honestly
    using var hybridVmLive = new BrulionViewModel(n3, rustRouter, ownsRouter: false);
    Require(
        hybridVmLive.IsRustCryptoAttached && hybridVmLive.IsRustHostEffectAttached,
        "Live hybrid VM must report IsRustCryptoAttached=true and IsRustHostEffectAttached=true");
    Require(
        hybridVmLive.CryptoTcbBannerText.Contains("ABI v1", StringComparison.Ordinal)
            && hybridVmLive.CryptoTcbBannerText.Contains("HostEffects", StringComparison.Ordinal),
        $"Unexpected live banner: {hybridVmLive.CryptoTcbBannerText}");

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

// 18. Double-dispose safety & post-dispose guard on BrulionSession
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
    $"diskPersistence=OK hostCall=host_tls_required+host_runtime_required i18n='23 zadania' trayLockRedacted=true)");
