using System;
using System.Collections.Generic;
using System.Globalization;
using System.Text;

namespace Brulion.WinUI;

/// <summary>One vector stroke point recorded on the WinUI 3 <c>DrawingBoard</c> canvas.</summary>
public readonly record struct BrulionStrokePoint(double X, double Y);

/// <summary>One vector stroke element serialized into canonical Brulion drawing JSON (<c>version: 1</c>).</summary>
public sealed record BrulionDrawingStroke(
    string Id,
    string Color,
    double StrokeWidth,
    IReadOnlyList<BrulionStrokePoint> Points);

/// <summary>
/// Domain query/mutation helper backing all 21 <see cref="BrulionDestinationKind"/> views
/// over live <see cref="BrulionSession"/> RPCs and host commands.
/// </summary>
public sealed class BrulionWorkspaceDomainViewModel
{
    private readonly BrulionSession _session;

    public BrulionWorkspaceDomainViewModel(BrulionSession session)
    {
        _session = session ?? throw new ArgumentNullException(nameof(session));
    }

    public BrulionRpcResponse LoadDestinationData(
        BrulionDestinationKind kind,
        string activePageId,
        string isoDate = "2026-12-26",
        string rangeStart = "2026-12-01",
        string rangeEnd = "2026-12-31",
        string searchQuery = "") => kind switch
        {
            BrulionDestinationKind.Journal => OpenJournal(isoDate),
            BrulionDestinationKind.Calendar => OpenCalendarRange(rangeStart, rangeEnd),
            BrulionDestinationKind.Tasks => OpenTasks(includeDone: true),
            BrulionDestinationKind.Flashcards => OpenFlashcardsDue(),
            BrulionDestinationKind.Habits => OpenHabitsSummary(),
            BrulionDestinationKind.Gym => OpenGymSummary(),
            BrulionDestinationKind.Canvas => OpenCanvasList(),
            BrulionDestinationKind.Bases => OpenBasesList(),
            BrulionDestinationKind.AllPages => OpenAllPages(),
            BrulionDestinationKind.Tags => OpenTags(canonical: true),
            BrulionDestinationKind.Graph => OpenGraph(),
            BrulionDestinationKind.Search => Search(searchQuery),
            BrulionDestinationKind.Attachments => OpenAttachments(),
            BrulionDestinationKind.Agents => OpenAgentsList(),
            BrulionDestinationKind.Projects => OpenProjectsList(),
            BrulionDestinationKind.Extensions => OpenExtensionsList(),
            BrulionDestinationKind.Extension => OpenExtensionContributions(),
            BrulionDestinationKind.Settings => _session.RpcRaw("settings.get", "{}"),
            BrulionDestinationKind.Page => string.IsNullOrWhiteSpace(activePageId)
                ? _session.RpcRaw("tree.list", "{}")
                : OpenPage(activePageId),
            BrulionDestinationKind.Pdf => InspectPdf(string.IsNullOrWhiteSpace(activePageId) ? "document.pdf" : activePageId),
            BrulionDestinationKind.WebViewer => CheckWebPictureFetch("https://example.invalid/preview.png"),
            _ => throw new ArgumentOutOfRangeException(nameof(kind), kind, "Unknown Brulion destination."),
        };

    public BrulionRpcResponse OpenJournal(string isoDate) =>
        _session.RpcRaw("journal.dayPage", $"{{\"date\":\"{BrulionViewModel.EscapeJson(isoDate)}\"}}");

    public BrulionRpcResponse OpenCalendarRange(string startIso, string endIso) =>
        _session.RpcRaw(
            "calendar.range",
            $"{{\"start\":\"{BrulionViewModel.EscapeJson(startIso)}\",\"end\":\"{BrulionViewModel.EscapeJson(endIso)}\"}}");

    public BrulionRpcResponse OpenTasks(bool includeDone = true) =>
        _session.RpcRaw("tasks.list", $"{{\"includeDone\":{(includeDone ? "true" : "false")}}}");

    public BrulionRpcResponse OpenFlashcardsDue() => _session.RpcRaw("flashcards.due", "{}");

    public BrulionRpcResponse OpenHabitsSummary() => _session.RpcRaw("habits.summary", "{}");

    public BrulionRpcResponse OpenGymSummary() => _session.RpcRaw("gym.summary", "{}");

    public BrulionRpcResponse OpenCanvasList() => _session.RpcRaw("canvas.list", "{}");

    public BrulionRpcResponse OpenBasesList() => _session.RpcRaw("bases.list", "{}");

    public BrulionRpcResponse OpenAllPages(string folder = "") =>
        string.IsNullOrEmpty(folder)
            ? _session.RpcRaw("pages.listMeta", "{}")
            : _session.RpcRaw("pages.listMeta", $"{{\"folder\":\"{BrulionViewModel.EscapeJson(folder)}\"}}");

    public BrulionRpcResponse OpenTags(bool canonical = true) =>
        _session.RpcRaw("tags.list", canonical ? "{\"canonical\":true}" : "{}");

    public BrulionRpcResponse OpenGraph() => _session.RpcRaw("graph.data", "{}");

    public BrulionRpcResponse Search(string query) =>
        _session.RpcRaw("search.query", $"{{\"query\":\"{BrulionViewModel.EscapeJson(query)}\"}}");

    public BrulionRpcResponse OpenAttachments() => _session.RpcRaw("attachments.list", "{}");

    public BrulionRpcResponse OpenAgentsList() => _session.RpcRaw("agents.list", "{}");

    public BrulionRpcResponse OpenProjectsList() => _session.RpcRaw("projects.list", "{}");

    public BrulionRpcResponse OpenExtensionsList() => _session.RpcRaw("extensions.list", "{}");

    public BrulionRpcResponse OpenExtensionContributions() => _session.RpcRaw("extensions.contributions", "{}");

    public BrulionRpcResponse OpenPage(string pageId) =>
        _session.RpcRaw("page.read", $"{{\"pageId\":\"{BrulionViewModel.EscapeJson(pageId)}\"}}");

    public BrulionRpcResponse RenamePage(string pageId, string newPath) =>
        _session.RpcRaw(
            "page.rename",
            $"{{\"pageId\":\"{BrulionViewModel.EscapeJson(pageId)}\",\"newPath\":\"{BrulionViewModel.EscapeJson(newPath)}\"}}");

    public BrulionRpcResponse MovePage(string pageId, string targetFolder) =>
        _session.RpcRaw(
            "page.move",
            $"{{\"pageId\":\"{BrulionViewModel.EscapeJson(pageId)}\",\"targetFolder\":\"{BrulionViewModel.EscapeJson(targetFolder)}\"}}");

    public BrulionRpcResponse TrashPage(string path) =>
        _session.RpcRaw("cleanup.trash", $"{{\"path\":\"{BrulionViewModel.EscapeJson(path)}\"}}");

    public BrulionRpcResponse ListTrash() => _session.RpcRaw("trash.list", "{}");

    public BrulionRpcResponse RestoreTrash(string entryId) =>
        _session.RpcRaw("trash.restore", $"{{\"entryId\":\"{BrulionViewModel.EscapeJson(entryId)}\"}}");

    public BrulionRpcResponse AddTask(string text, string? pageId = null) =>
        string.IsNullOrWhiteSpace(pageId)
            ? _session.RpcRaw("tasks.add", $"{{\"text\":\"{BrulionViewModel.EscapeJson(text)}\"}}")
            : _session.RpcRaw(
                "tasks.add",
                $"{{\"pageId\":\"{BrulionViewModel.EscapeJson(pageId)}\",\"text\":\"{BrulionViewModel.EscapeJson(text)}\"}}");

    public BrulionRpcResponse SaveTemplateFromPage(string sourcePath, string templateName) =>
        _session.RpcRaw(
            "templates.saveFromPage",
            $"{{\"sourcePath\":\"{BrulionViewModel.EscapeJson(sourcePath)}\",\"templateName\":\"{BrulionViewModel.EscapeJson(templateName)}\"}}");

    public BrulionRpcResponse ListTemplates() => _session.RpcRaw("templates.list", "{}");

    public BrulionRpcResponse CreatePageFromTemplate(string templatePath, string targetPath, string title) =>
        _session.RpcRaw(
            "templates.createPage",
            $"{{\"templatePath\":\"{BrulionViewModel.EscapeJson(templatePath)}\",\"targetPath\":\"{BrulionViewModel.EscapeJson(targetPath)}\",\"title\":\"{BrulionViewModel.EscapeJson(title)}\"}}");

    public BrulionRpcResponse InsertTemplate(string templatePath, string title) =>
        _session.RpcRaw(
            "templates.insert",
            $"{{\"templatePath\":\"{BrulionViewModel.EscapeJson(templatePath)}\",\"title\":\"{BrulionViewModel.EscapeJson(title)}\"}}");

    public BrulionRpcResponse GetLocalSyncStatus(string targetDir) =>
        _session.RpcRaw(
            "sync.status",
            $"{{\"backend\":\"local\",\"target\":\"{BrulionViewModel.EscapeJson(BrulionViewModel.NormalizeVaultRootPath(targetDir))}\",\"enabled\":true}}");

    public BrulionRpcResponse TriggerLocalSync(string targetDir) =>
        _session.RpcRaw(
            "sync.trigger",
            $"{{\"backend\":\"local\",\"target\":\"{BrulionViewModel.EscapeJson(BrulionViewModel.NormalizeVaultRootPath(targetDir))}\",\"enabled\":true}}");

    public BrulionRpcResponse ToggleTask(string pageId, ulong lineIdx) =>
        _session.RpcRaw(
            "tasks.toggle",
            $"{{\"pageId\":\"{BrulionViewModel.EscapeJson(pageId)}\",\"lineIdx\":{lineIdx}}}");

    public BrulionRpcResponse ReviewFlashcard(string cardId, string grade) =>
        _session.RpcRaw(
            "flashcards.review",
            $"{{\"cardId\":\"{BrulionViewModel.EscapeJson(cardId)}\",\"grade\":\"{BrulionViewModel.EscapeJson(grade)}\"}}");

    public BrulionRpcResponse CreateHabit(string name, string schedule = "daily", string path = "Nawyki.md") =>
        _session.RpcRaw(
            "habits.create",
            $"{{\"name\":\"{BrulionViewModel.EscapeJson(name)}\",\"schedule\":\"{BrulionViewModel.EscapeJson(schedule)}\",\"path\":\"{BrulionViewModel.EscapeJson(path)}\"}}");

    public BrulionRpcResponse ToggleHabit(string name, string? isoDate = null) =>
        string.IsNullOrWhiteSpace(isoDate)
            ? _session.RpcRaw("habits.toggle", $"{{\"name\":\"{BrulionViewModel.EscapeJson(name)}\"}}")
            : _session.RpcRaw(
                "habits.toggle",
                $"{{\"name\":\"{BrulionViewModel.EscapeJson(name)}\",\"date\":\"{BrulionViewModel.EscapeJson(isoDate)}\"}}");

    public BrulionRpcResponse LogGymSet(
        string exercise,
        double weightKg,
        ulong reps,
        ulong sets,
        string? isoDate = null)
    {
        string w = weightKg.ToString(CultureInfo.InvariantCulture);
        return string.IsNullOrWhiteSpace(isoDate)
            ? _session.RpcRaw(
                "gym.logSet",
                $"{{\"exercise\":\"{BrulionViewModel.EscapeJson(exercise)}\",\"weightKg\":{w},\"reps\":{reps},\"sets\":{sets}}}")
            : _session.RpcRaw(
                "gym.logSet",
                $"{{\"exercise\":\"{BrulionViewModel.EscapeJson(exercise)}\",\"weightKg\":{w},\"reps\":{reps},\"sets\":{sets},\"date\":\"{BrulionViewModel.EscapeJson(isoDate)}\"}}");
    }

    public BrulionRpcResponse LogGymWeight(double weightKg, string? isoDate = null)
    {
        string w = weightKg.ToString(CultureInfo.InvariantCulture);
        return string.IsNullOrWhiteSpace(isoDate)
            ? _session.RpcRaw("gym.logWeight", $"{{\"weightKg\":{w}}}")
            : _session.RpcRaw(
                "gym.logWeight",
                $"{{\"weightKg\":{w},\"date\":\"{BrulionViewModel.EscapeJson(isoDate)}\"}}");
    }

    public BrulionRpcResponse ReadCanvas(string path) =>
        _session.RpcRaw("canvas.read", $"{{\"path\":\"{BrulionViewModel.EscapeJson(path)}\"}}");

    public BrulionRpcResponse SaveCanvas(string path, string canvasJson) =>
        _session.RpcRaw(
            "canvas.save",
            $"{{\"path\":\"{BrulionViewModel.EscapeJson(path)}\",\"json\":\"{BrulionViewModel.EscapeJson(canvasJson)}\"}}");

    public BrulionRpcResponse EvaluateBase(string path, string viewName = "") =>
        string.IsNullOrWhiteSpace(viewName)
            ? _session.RpcRaw("bases.evaluate", $"{{\"path\":\"{BrulionViewModel.EscapeJson(path)}\"}}")
            : _session.RpcRaw(
                "bases.evaluate",
                $"{{\"path\":\"{BrulionViewModel.EscapeJson(path)}\",\"viewName\":\"{BrulionViewModel.EscapeJson(viewName)}\"}}");

    public BrulionRpcResponse SaveBase(string path, string yaml) =>
        _session.RpcRaw(
            "bases.save",
            $"{{\"path\":\"{BrulionViewModel.EscapeJson(path)}\",\"yaml\":\"{BrulionViewModel.EscapeJson(yaml)}\"}}");

    public BrulionRpcResponse SaveBaseCell(string pageId, string key, string value) =>
        _session.RpcRaw(
            "bases.saveCells",
            $"{{\"pageId\":\"{BrulionViewModel.EscapeJson(pageId)}\",\"key\":\"{BrulionViewModel.EscapeJson(key)}\",\"value\":\"{BrulionViewModel.EscapeJson(value)}\"}}");

    public BrulionRpcResponse ToggleExtension(string extId, bool enabled) =>
        _session.RpcRaw(
            "extensions.toggle",
            $"{{\"extId\":\"{BrulionViewModel.EscapeJson(extId)}\",\"enabled\":{(enabled ? "true" : "false")}}}");

    public BrulionRpcResponse ActivateExtensionContribution(string extId, string kind, string contribId) =>
        _session.RpcRaw(
            "extensions.activateContribution",
            $"{{\"extId\":\"{BrulionViewModel.EscapeJson(extId)}\",\"kind\":\"{BrulionViewModel.EscapeJson(kind)}\",\"contribId\":\"{BrulionViewModel.EscapeJson(contribId)}\"}}");

    public BrulionRpcResponse SandboxRenderExtensionView(string extId, string viewId) =>
        _session.RpcRaw(
            "extensions.sandboxRenderView",
            $"{{\"extId\":\"{BrulionViewModel.EscapeJson(extId)}\",\"viewId\":\"{BrulionViewModel.EscapeJson(viewId)}\"}}");

    public BrulionRpcResponse RunExtensionCommand(string extId, string commandId, string args = "") =>
        _session.RpcRaw(
            "extensions.runCommand",
            $"{{\"extId\":\"{BrulionViewModel.EscapeJson(extId)}\",\"commandId\":\"{BrulionViewModel.EscapeJson(commandId)}\",\"args\":\"{BrulionViewModel.EscapeJson(args)}\"}}");

    public BrulionRpcResponse RecordAgentTurn(string threadId, string role, string content, string nowIso) =>
        _session.RpcRaw(
            "agents.recordTurn",
            $"{{\"threadId\":\"{BrulionViewModel.EscapeJson(threadId)}\"," +
            $"\"role\":\"{BrulionViewModel.EscapeJson(role)}\"," +
            $"\"content\":\"{BrulionViewModel.EscapeJson(content)}\"," +
            $"\"nowIso\":\"{BrulionViewModel.EscapeJson(nowIso)}\"}}");

    public BrulionRpcResponse InspectPdf(string path) =>
        _session.HostCallRaw("pdf_inspect", $"{{\"path\":\"{BrulionViewModel.EscapeJson(path)}\"}}");

    /// <summary>Honest TLS boundary check for remote web media (fails closed with <c>host_tls_required</c>).</summary>
    public BrulionRpcResponse CheckWebPictureFetch(string url) =>
        _session.HostCallRaw("webpicture_download", $"{{\"url\":\"{BrulionViewModel.EscapeJson(url)}\"}}");
}

/// <summary>Vim keystroke engine backed by Blood <c>vim.feed</c> and <c>vim.reset</c>.</summary>
public sealed class BrulionVimViewModel
{
    private readonly BrulionSession _session;

    public BrulionVimViewModel(BrulionSession session)
    {
        _session = session ?? throw new ArgumentNullException(nameof(session));
    }

    public BrulionRpcResponse Feed(string text, string keys) =>
        _session.RpcRaw(
            "vim.feed",
            $"{{\"text\":\"{BrulionViewModel.EscapeJson(text)}\",\"keys\":\"{BrulionViewModel.EscapeJson(keys)}\"}}");

    public BrulionRpcResponse Reset(string text = "") =>
        _session.RpcRaw(
            "vim.reset",
            string.IsNullOrEmpty(text)
                ? "{}"
                : $"{{\"text\":\"{BrulionViewModel.EscapeJson(text)}\"}}");
}

/// <summary>
/// Backing helpers for all 6 auxiliary workflows: <c>StartView</c>, <c>IntroView</c>,
/// <c>DrawingBoard</c>, <c>ScanView</c>, <c>BackupsView</c>, and <c>LogsView</c>.
/// </summary>
public sealed class BrulionAuxiliaryDomainViewModel
{
    private readonly BrulionSession _session;

    public BrulionAuxiliaryDomainViewModel(BrulionSession session)
    {
        _session = session ?? throw new ArgumentNullException(nameof(session));
    }

    public BrulionRpcResponse OpenAuxiliary(BrulionAuxiliaryView view) => view switch
    {
        BrulionAuxiliaryView.StartView => GetEngineStatus(),
        BrulionAuxiliaryView.IntroView => GetBootstrapInfo(),
        BrulionAuxiliaryView.DrawingBoard => ListDrawings(),
        BrulionAuxiliaryView.ScanView => DetectScanCorners("scan-input.png"),
        BrulionAuxiliaryView.BackupsView => ListBackups(),
        BrulionAuxiliaryView.LogsView => GetLogs(),
        _ => throw new ArgumentOutOfRangeException(nameof(view), view, "Unknown auxiliary view."),
    };

    // StartView
    public BrulionRpcResponse GetEngineStatus() => _session.HostCallRaw("blood_engine_status", "{}");
    public BrulionRpcResponse GetVaultStatus() => _session.RpcRaw("vault.status", "{}");

    // IntroView
    public BrulionRpcResponse GetBootstrapInfo() => _session.RpcRaw("app.bootstrap", "{}");
    public string GetWelcomeLabel(string locale) => BrulionNative.I18nTranslate(locale, "app.name");

    // DrawingBoard
    public BrulionRpcResponse ListDrawings() => _session.RpcRaw("drawing.list", "{}");
    public BrulionRpcResponse ReadDrawing(string path) =>
        _session.RpcRaw("drawing.read", $"{{\"path\":\"{BrulionViewModel.EscapeJson(path)}\"}}");

    public BrulionRpcResponse SaveDrawing(string path, string drawingJson) =>
        _session.RpcRaw(
            "drawing.save",
            $"{{\"path\":\"{BrulionViewModel.EscapeJson(path)}\",\"json\":\"{BrulionViewModel.EscapeJson(drawingJson)}\"}}");

    public BrulionRpcResponse SaveStrokes(
        string path,
        string backgroundHex,
        IReadOnlyList<BrulionDrawingStroke> strokes)
    {
        string json = SerializeDrawingJson(backgroundHex, strokes);
        return SaveDrawing(path, json);
    }

    public BrulionRpcResponse SaveDrawingDocument(string path, BrulionDrawingDocument doc)
    {
        ArgumentNullException.ThrowIfNull(doc);
        string json = doc.SerializeBrulionDrawingJson();
        BrulionRpcResponse resp = SaveDrawing(path, json);
        if (resp.IsOk)
        {
            doc.MarkClean();
        }
        return resp;
    }

    public BrulionRpcResponse ImportExcalidraw(string excalidrawJson) =>
        _session.RpcRaw(
            "drawing.importExcalidraw",
            $"{{\"json\":\"{BrulionViewModel.EscapeJson(excalidrawJson)}\"}}");

    public static string SerializeDrawingJson(string backgroundHex, IReadOnlyList<BrulionDrawingStroke> strokes)
    {
        var sb = new StringBuilder(256);
        sb.Append("{\"version\":1,\"background\":\"");
        sb.Append(BrulionViewModel.EscapeJson(string.IsNullOrWhiteSpace(backgroundHex) ? "#000000" : backgroundHex));
        sb.Append("\",\"elements\":[");
        int emitted = 0;
        for (int i = 0; i < strokes.Count; i++)
        {
            BrulionDrawingStroke s = strokes[i];
            if (s.Points.Count == 0)
            {
                continue;
            }
            double minX = s.Points[0].X;
            double minY = s.Points[0].Y;
            double maxX = minX;
            double maxY = minY;
            for (int p = 1; p < s.Points.Count; p++)
            {
                BrulionStrokePoint pt = s.Points[p];
                if (pt.X < minX) minX = pt.X;
                if (pt.Y < minY) minY = pt.Y;
                if (pt.X > maxX) maxX = pt.X;
                if (pt.Y > maxY) maxY = pt.Y;
            }
            double width = maxX - minX;
            double height = maxY - minY;

            if (emitted > 0)
            {
                sb.Append(',');
            }
            emitted++;
            sb.Append("{\"id\":\"");
            sb.Append(BrulionViewModel.EscapeJson(s.Id));
            sb.Append("\",\"type\":\"freedraw\",\"x\":");
            sb.Append(minX.ToString(CultureInfo.InvariantCulture));
            sb.Append(",\"y\":");
            sb.Append(minY.ToString(CultureInfo.InvariantCulture));
            sb.Append(",\"width\":");
            sb.Append(width.ToString(CultureInfo.InvariantCulture));
            sb.Append(",\"height\":");
            sb.Append(height.ToString(CultureInfo.InvariantCulture));
            sb.Append(",\"strokeColor\":\"");
            sb.Append(BrulionViewModel.EscapeJson(s.Color));
            sb.Append("\",\"strokeWidth\":");
            sb.Append(s.StrokeWidth.ToString(CultureInfo.InvariantCulture));
            sb.Append(",\"opacity\":100,\"points\":[");
            for (int p = 0; p < s.Points.Count; p++)
            {
                if (p > 0)
                {
                    sb.Append(',');
                }
                sb.Append('[');
                sb.Append((s.Points[p].X - minX).ToString(CultureInfo.InvariantCulture));
                sb.Append(',');
                sb.Append((s.Points[p].Y - minY).ToString(CultureInfo.InvariantCulture));
                sb.Append(']');
            }
            sb.Append("]}");
        }
        sb.Append("]}");
        return sb.ToString();
    }

    // ScanView — honestly fail-closed until host image/PDF codec runtimes are attached.
    public BrulionRpcResponse DetectScanCorners(string imagePath) =>
        _session.HostCallRaw("docscan_detect_corners", $"{{\"path\":\"{BrulionViewModel.EscapeJson(imagePath)}\"}}");

    public BrulionRpcResponse ExportScanToPdf(string outputPath) =>
        _session.HostCallRaw("docscan_to_pdf", $"{{\"path\":\"{BrulionViewModel.EscapeJson(outputPath)}\"}}");

    // BackupsView
    public BrulionRpcResponse ListBackups() => _session.RpcRaw("backups.list", "{}");
    public BrulionRpcResponse CreateBackup() => _session.RpcRaw("backups.create", "{}");
    public BrulionRpcResponse RestoreBackup(string backupId) =>
        _session.RpcRaw("backups.restore", $"{{\"backupId\":\"{BrulionViewModel.EscapeJson(backupId)}\"}}");

    // LogsView
    public BrulionRpcResponse LogEvent(string level, string source, string message) =>
        _session.HostCallRaw(
            "diag_log_event",
            $"{{\"level\":\"{BrulionViewModel.EscapeJson(level)}\"," +
            $"\"source\":\"{BrulionViewModel.EscapeJson(source)}\"," +
            $"\"message\":\"{BrulionViewModel.EscapeJson(message)}\"}}");

    public BrulionRpcResponse GetLogs() => _session.HostCallRaw("diag_get_logs", "{}");
    public BrulionRpcResponse ClearLogs() => _session.HostCallRaw("diag_clear_logs", "{}");
}

/// <summary>Result snapshot for a single <see cref="BrulionSettingsSectionId"/> load.</summary>
public sealed record BrulionSettingsSectionSnapshot(
    BrulionSettingsSectionDescriptor Descriptor,
    bool IsAndroidOnly,
    BrulionRpcResponse Response,
    string DisplaySummary);

/// <summary>Backing helper for all 20 canonical <see cref="BrulionSettingsSectionId"/> sections.</summary>
public sealed class BrulionSettingsDomainViewModel
{
    private readonly BrulionSession _session;

    public BrulionSettingsDomainViewModel(BrulionSession session)
    {
        _session = session ?? throw new ArgumentNullException(nameof(session));
    }

    public BrulionSettingsSectionSnapshot LoadSection(BrulionSettingsSectionId section)
    {
        BrulionSettingsSectionDescriptor desc = BrulionRegistries.GetSettingsSection(section);
        if (desc.IsAndroidOnly)
        {
            var unsupported = new BrulionRpcResponse(
                BrulionStatus.RpcError,
                "{\"ok\":false,\"error_code\":\"platform_android_only\",\"error_message\":\"Android settings (FLAG_SECURE, exact alarm channel, widgets) are Android-only and not applicable on Windows WinUI 3.\"}");
            return new BrulionSettingsSectionSnapshot(
                desc,
                IsAndroidOnly: true,
                unsupported,
                desc.PlatformNote);
        }

        BrulionRpcResponse response = section switch
        {
            BrulionSettingsSectionId.Appearance => _session.RpcRaw("theme.getCssVariables", "{}"),
            BrulionSettingsSectionId.Editor => _session.RpcRaw("settings.get", "{}"),
            BrulionSettingsSectionId.Layout => _session.RpcRaw("layout.get", "{}"),
            BrulionSettingsSectionId.Shortcuts => _session.RpcRaw("hotkeys.list", "{}"),
            BrulionSettingsSectionId.Language => _session.RpcRaw("settings.get", "{}"),
            BrulionSettingsSectionId.Vault => _session.RpcRaw("vault.status", "{}"),
            BrulionSettingsSectionId.Sync => _session.HostCallRaw("sync_get_config", "{}"),
            BrulionSettingsSectionId.Ai => _session.HostCallRaw("ai_get_config", "{}"),
            BrulionSettingsSectionId.Media => _session.HostCallRaw("speech_models_status", "{}"),
            BrulionSettingsSectionId.Security => _session.RpcRaw("encryption.status", "{}"),
            BrulionSettingsSectionId.Reminders => _session.HostCallRaw("reminders_status", "{}"),
            BrulionSettingsSectionId.Backups => _session.RpcRaw("backups.list", "{}"),
            BrulionSettingsSectionId.System => _session.HostCallRaw("desktop_get_settings", "{}"),
            BrulionSettingsSectionId.About => _session.HostCallRaw("blood_engine_status", "{}"),
            BrulionSettingsSectionId.Integrations => _session.HostCallRaw("github_get_config", "{}"),
            BrulionSettingsSectionId.Automation => _session.HostCallRaw("automation_rules_list", "{}"),
            BrulionSettingsSectionId.Io => _session.RpcRaw("io.formats", "{}"),
            BrulionSettingsSectionId.Publish => _session.HostCallRaw("publish_list_targets", "{}"),
            BrulionSettingsSectionId.Extensions => _session.RpcRaw("extensions.list", "{}"),
            _ => throw new ArgumentOutOfRangeException(nameof(section), section, "Unknown settings section."),
        };

        string summary = response.IsOk
            ? desc.PlatformNote
            : $"{desc.PlatformNote} [{response.ExtractErrorCode() ?? response.Status.ToString()}]";

        return new BrulionSettingsSectionSnapshot(desc, IsAndroidOnly: false, response, summary);
    }

    public BrulionRpcResponse SaveSyncConfig(string configJson) =>
        _session.HostCallRaw("sync_save_config", configJson);

    public BrulionRpcResponse GetSyncConfig() =>
        _session.HostCallRaw("sync_get_config", "{}");

    public BrulionRpcResponse SyncGithubNow() =>
        _session.HostCallRaw("github_sync_now", "{}");

    public BrulionRpcResponse ExecuteCodeTerminal(string command) =>
        _session.HostCallRaw("code_terminal_exec", $"{{\"command\":\"{BrulionViewModel.EscapeJson(command)}\"}}");
}

/// <summary>
/// AI/ACP streaming turn &amp; lossless FIFO prompt queue helper backed by
/// <see cref="BrulionSession.UiActionRaw"/> (<c>agent_stream_*</c>).
/// </summary>
public sealed class BrulionAgentStreamViewModel
{
    private readonly BrulionSession _session;

    public BrulionAgentStreamViewModel(BrulionSession session)
    {
        _session = session ?? throw new ArgumentNullException(nameof(session));
    }

    public BrulionRpcResponse StartOrQueue(string threadId, string prompt) =>
        _session.UiActionRaw(
            $"{{\"action\":\"agent_stream_start\",\"thread_id\":\"{BrulionViewModel.EscapeJson(threadId)}\"," +
            $"\"prompt\":\"{BrulionViewModel.EscapeJson(prompt)}\"}}");

    public BrulionRpcResponse AppendDelta(string threadId, string delta) =>
        _session.UiActionRaw(
            $"{{\"action\":\"agent_stream_delta\",\"thread_id\":\"{BrulionViewModel.EscapeJson(threadId)}\"," +
            $"\"delta\":\"{BrulionViewModel.EscapeJson(delta)}\"}}");

    public BrulionRpcResponse Enqueue(string threadId, string prompt) =>
        _session.UiActionRaw(
            $"{{\"action\":\"agent_stream_queue\",\"thread_id\":\"{BrulionViewModel.EscapeJson(threadId)}\"," +
            $"\"prompt\":\"{BrulionViewModel.EscapeJson(prompt)}\"}}");

    public BrulionRpcResponse SetPermission(string threadId, string permissionId, string summary, bool resolved) =>
        _session.UiActionRaw(
            $"{{\"action\":\"agent_stream_permission\",\"thread_id\":\"{BrulionViewModel.EscapeJson(threadId)}\"," +
            $"\"permission_id\":\"{BrulionViewModel.EscapeJson(permissionId)}\"," +
            $"\"summary\":\"{BrulionViewModel.EscapeJson(summary)}\"," +
            $"\"resolved\":{(resolved ? "true" : "false")}}}");

    public BrulionRpcResponse FinishTurn(string threadId, string error = "") =>
        _session.UiActionRaw(
            $"{{\"action\":\"agent_stream_finish\",\"thread_id\":\"{BrulionViewModel.EscapeJson(threadId)}\"," +
            $"\"error\":\"{BrulionViewModel.EscapeJson(error)}\"}}");

    public BrulionRpcResponse CancelTurn(string threadId) =>
        _session.UiActionRaw(
            $"{{\"action\":\"agent_stream_cancel\",\"thread_id\":\"{BrulionViewModel.EscapeJson(threadId)}\"}}");

    public BrulionRpcResponse GetThreadState(string threadId) =>
        _session.UiActionRaw(
            $"{{\"action\":\"agent_stream_state\",\"thread_id\":\"{BrulionViewModel.EscapeJson(threadId)}\"}}");
}
