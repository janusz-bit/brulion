using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Text.Json;

namespace Brulion.WinUI;

/// <summary>One row in the collapsible vault folder/page sidebar tree.</summary>
public sealed record BrulionTreeItemModel(
    string Id,
    string Name,
    string Path,
    string Folder,
    int Depth,
    bool IsFolder,
    bool IsExpanded,
    string Glyph,
    string AutomationId)
{
    public string DisplayLabel => IsFolder
        ? $"{new string(' ', Depth * 2)}{(IsExpanded ? "▾" : "▸")} {Name}"
        : $"{new string(' ', Depth * 2)}• {Name}";

    public double IndentPixels => Depth * 14.0;
}

/// <summary>Structured task row decoded from <c>tasks.list</c>.</summary>
public sealed record BrulionTaskItemModel(
    string Path,
    ulong LineIdx,
    string Text,
    string Status,
    bool IsDone,
    string Priority,
    string DueDate)
{
    public string AutomationId => $"task.{BrulionJsonDecoders.SanitizeId(Path)}.{LineIdx}";

    public string Subtitle
    {
        get
        {
            var parts = new List<string>(3);
            if (!string.IsNullOrWhiteSpace(Path))
            {
                parts.Add(Path);
            }
            if (!string.IsNullOrWhiteSpace(Priority) && !string.Equals(Priority, "None", StringComparison.OrdinalIgnoreCase))
            {
                parts.Add(Priority);
            }
            if (!string.IsNullOrWhiteSpace(DueDate))
            {
                parts.Add(DueDate);
            }
            return string.Join(" · ", parts);
        }
    }
}

/// <summary>Structured note metadata decoded from <c>pages.listMeta</c>.</summary>
public sealed record BrulionPageMetaModel(
    string Path,
    string Title,
    string Folder,
    bool IsFavorite,
    IReadOnlyList<string> Tags,
    ulong WordCount,
    ulong TaskCount,
    ulong LinkCount)
{
    public string DisplayTitle => string.IsNullOrWhiteSpace(Title) ? Path : Title;

    public string SummaryText
    {
        get
        {
            var parts = new List<string>(4);
            if (!string.IsNullOrWhiteSpace(Folder))
            {
                parts.Add(Folder);
            }
            parts.Add($"{WordCount} words");
            if (TaskCount > 0)
            {
                parts.Add($"{TaskCount} tasks");
            }
            if (LinkCount > 0)
            {
                parts.Add($"{LinkCount} links");
            }
            return string.Join(" · ", parts);
        }
    }

    public string TagsSummary => Tags.Count == 0 ? string.Empty : string.Join(" ", Tags.Select(t => t.StartsWith('#') ? t : $"#{t}"));
}

/// <summary>Ranked full-text search hit decoded from <c>search.query</c>.</summary>
public sealed record BrulionSearchHitModel(
    string Path,
    string Title,
    ulong Score,
    string Snippet)
{
    public string DisplayTitle => string.IsNullOrWhiteSpace(Title) ? Path : Title;
    public string Subtitle => string.IsNullOrWhiteSpace(Snippet) ? Path : $"{Path} — {Snippet}";
}

/// <summary>Canonical tag entry decoded from <c>tags.list</c>.</summary>
public sealed record BrulionTagItemModel(
    string Tag,
    ulong PageCount,
    string Parent,
    IReadOnlyList<string> PageIds)
{
    public string DisplayLabel => Tag.StartsWith('#') ? Tag : $"#{Tag}";
    public string CountLabel => $"{PageCount}";
}

/// <summary>Calendar row decoded from <c>calendar.range</c>.</summary>
public sealed record BrulionCalendarItemModel(
    string Date,
    string Kind,
    string Title,
    string Path,
    ulong LineIdx)
{
    public string Subtitle => string.IsNullOrWhiteSpace(Path) ? $"{Date} · {Kind}" : $"{Date} · {Kind} · {Path}";
}

/// <summary>Spaced-repetition flashcard decoded from <c>flashcards.due</c>.</summary>
public sealed record BrulionFlashcardModel(
    string Id,
    string Kind,
    string Question,
    string Answer,
    string Deck,
    string Path,
    ulong Line,
    string DueDate,
    string State)
{
    public string MetaLine
    {
        get
        {
            var parts = new List<string>(3);
            if (!string.IsNullOrWhiteSpace(Deck))
            {
                parts.Add(Deck);
            }
            if (!string.IsNullOrWhiteSpace(Path))
            {
                parts.Add(Path);
            }
            if (!string.IsNullOrWhiteSpace(DueDate))
            {
                parts.Add(DueDate);
            }
            return string.Join(" · ", parts);
        }
    }
}

/// <summary>Habit streak summary decoded from <c>habits.summary</c>.</summary>
public sealed record BrulionHabitSummaryModel(
    string Name,
    string Schedule,
    ulong TotalChecks,
    ulong CurrentStreak,
    ulong LongestStreak)
{
    public string StreakSummary => $"{Schedule} · streak {CurrentStreak} (best {LongestStreak}) · {TotalChecks} total";
}

/// <summary>Weekly muscle-group volume decoded from <c>gym.summary</c>.</summary>
public sealed record BrulionMuscleVolumeModel(
    string WeekLabel,
    string Muscle,
    double EffectiveSets,
    double TonnageKg)
{
    public string Summary => $"{WeekLabel} · {Muscle}: {EffectiveSets:0.#} sets ({TonnageKg:0.#} kg)";
}

/// <summary>Exercise personal record decoded from <c>gym.summary</c>.</summary>
public sealed record BrulionExercisePrModel(
    string ExerciseName,
    double MaxWeightKg,
    string MaxWeightDate,
    double MaxE1rmKg,
    ulong MaxE1rmReps)
{
    public string Summary => string.IsNullOrWhiteSpace(MaxWeightDate)
        ? $"{ExerciseName}: {MaxWeightKg:0.#} kg (e1RM {MaxE1rmKg:0.#} kg × {MaxE1rmReps})"
        : $"{ExerciseName}: {MaxWeightKg:0.#} kg ({MaxWeightDate}, e1RM {MaxE1rmKg:0.#} kg)";
}

/// <summary>Aggregated gym dashboard decoded from <c>gym.summary</c>.</summary>
public sealed record BrulionGymSummaryModel(
    ulong SessionCount,
    double TotalTonnageKg,
    double? LatestWeightKg,
    string LatestWeightDate,
    double? MovingAvg7dKg,
    IReadOnlyList<BrulionMuscleVolumeModel> MuscleVolume,
    IReadOnlyList<BrulionExercisePrModel> PersonalRecords)
{
    public string HeadlineStats => LatestWeightKg is double w
        ? $"{SessionCount} sessions · {TotalTonnageKg:0.#} kg total · {w:0.#} kg"
        : $"{SessionCount} sessions · {TotalTonnageKg:0.#} kg total";
}

/// <summary>List entry for a <c>.canvas</c> file decoded from <c>canvas.list</c>.</summary>
public sealed record BrulionCanvasSummaryModel(string Path, string Title);

/// <summary>One node inside a JSON Canvas 1.0 document.</summary>
public sealed record BrulionCanvasNodeModel(
    string Id,
    string Kind,
    string Label,
    string File,
    double X,
    double Y,
    double Width,
    double Height)
{
    public string DisplayLabel => !string.IsNullOrWhiteSpace(Label)
        ? Label
        : !string.IsNullOrWhiteSpace(File)
            ? File
            : $"{Kind} ({Id})";

    public string MetaLine => $"{Kind} · ({X:0}, {Y:0}) · {Width:0}×{Height:0}";
}

/// <summary>One edge connecting two nodes inside a JSON Canvas 1.0 document.</summary>
public sealed record BrulionCanvasEdgeModel(string Id, string FromNode, string ToNode, string Label)
{
    public string DisplayLabel => string.IsNullOrWhiteSpace(Label)
        ? $"{FromNode} → {ToNode}"
        : $"{FromNode} → {ToNode} ({Label})";
}

/// <summary>Parsed JSON Canvas 1.0 board decoded from <c>canvas.read</c>.</summary>
public sealed record BrulionCanvasDocModel(
    string Path,
    IReadOnlyList<BrulionCanvasNodeModel> Nodes,
    IReadOnlyList<BrulionCanvasEdgeModel> Edges)
{
    public string Summary => $"{Nodes.Count} nodes · {Edges.Count} edges";
}

/// <summary>List entry for a <c>.base</c> file decoded from <c>bases.list</c>.</summary>
public sealed record BrulionBaseSummaryModel(string Path, string Title);

/// <summary>Column definition decoded from <c>bases.evaluate</c>.</summary>
public sealed record BrulionBaseColumnModel(string Id, string Label, bool IsFormula);

/// <summary>Row entry decoded from <c>bases.evaluate</c>.</summary>
public sealed record BrulionBaseRowModel(
    string Path,
    string Title,
    string Folder,
    IReadOnlyList<string> CellValues)
{
    public string DisplayTitle => string.IsNullOrWhiteSpace(Title) ? Path : Title;
    public string CellsSummary => CellValues.Count == 0 ? Folder : string.Join(" · ", CellValues.Where(v => !string.IsNullOrWhiteSpace(v)));
}

/// <summary>Evaluated Obsidian-style Base result decoded from <c>bases.evaluate</c>.</summary>
public sealed record BrulionBaseResultModel(
    string Path,
    string ViewName,
    string ViewType,
    string Notice,
    ulong TotalMatched,
    IReadOnlyList<BrulionBaseColumnModel> Columns,
    IReadOnlyList<BrulionBaseRowModel> Rows)
{
    public string HeaderSummary => string.IsNullOrWhiteSpace(ViewName)
        ? $"{TotalMatched} rows"
        : $"{ViewName} ({ViewType}) · {TotalMatched} rows";
}

/// <summary>Editable row model for the interactive WinUI 3 Bases table.</summary>
public sealed record BrulionBaseEditableRowModel(
    string Path,
    string Title,
    string Folder,
    IReadOnlyDictionary<string, string> CellsByColumn,
    IReadOnlyList<string> OrderedColumnIds,
    bool IsNew = false,
    bool IsModified = false)
{
    public string DisplayTitle => string.IsNullOrWhiteSpace(Title) ? Path : Title;

    public string GetCellValue(string columnId)
    {
        if (string.IsNullOrWhiteSpace(columnId))
        {
            return string.Empty;
        }
        if (CellsByColumn.TryGetValue(columnId, out string? value))
        {
            return value;
        }
        if (string.Equals(columnId, "file.name", StringComparison.OrdinalIgnoreCase))
        {
            return DisplayTitle;
        }
        if (string.Equals(columnId, "file.folder", StringComparison.OrdinalIgnoreCase))
        {
            return Folder;
        }
        if (string.Equals(columnId, "file.path", StringComparison.OrdinalIgnoreCase))
        {
            return Path;
        }
        return string.Empty;
    }

    public string CellsSummary
    {
        get
        {
            var parts = new List<string>(OrderedColumnIds.Count);
            foreach (string colId in OrderedColumnIds)
            {
                string val = GetCellValue(colId);
                if (!string.IsNullOrWhiteSpace(val))
                {
                    parts.Add($"{colId}: {val}");
                }
            }
            if (parts.Count == 0)
            {
                return Folder;
            }
            string marker = IsNew ? " [new]" : IsModified ? " [edited]" : string.Empty;
            return string.Join(" · ", parts) + marker;
        }
    }

    public string AutomationId => $"bases.row.{BrulionJsonDecoders.SanitizeId(string.IsNullOrWhiteSpace(Path) ? Title : Path)}";
}

/// <summary>Graph node decoded from <c>graph.data</c>.</summary>
public sealed record BrulionGraphNodeModel(string Id, string Title, ulong Degree)
{
    public string DisplayTitle => string.IsNullOrWhiteSpace(Title) ? Id : Title;
    public string DegreeLabel => $"{Degree} links";
}

/// <summary>Graph edge decoded from <c>graph.data</c>.</summary>
public sealed record BrulionGraphEdgeModel(string Source, string Target)
{
    public string DisplayLabel => $"{Source} → {Target}";
}

/// <summary>Graph snapshot decoded from <c>graph.data</c>.</summary>
public sealed record BrulionGraphDataModel(
    IReadOnlyList<BrulionGraphNodeModel> Nodes,
    IReadOnlyList<BrulionGraphEdgeModel> Edges)
{
    public string Summary => $"{Nodes.Count} nodes · {Edges.Count} edges";
}

/// <summary>Attachment metadata decoded from <c>attachments.list</c>.</summary>
public sealed record BrulionAttachmentModel(
    string RelPath,
    string FileName,
    string Extension,
    ulong SizeBytes,
    IReadOnlyList<string> ReferencedBy)
{
    public string FormattedSize => BrulionJsonDecoders.FormatByteSize(SizeBytes);
    public string Subtitle => ReferencedBy.Count == 0
        ? $"{Extension.ToUpperInvariant()} · {FormattedSize} · unreferenced"
        : $"{Extension.ToUpperInvariant()} · {FormattedSize} · {ReferencedBy.Count} refs";
}

/// <summary>Single AI Agent message turn decoded from <c>agents.list</c>.</summary>
public sealed record BrulionAgentTurnModel(
    string Id,
    string Role,
    string Content,
    string CreatedAt,
    string Status)
{
    public string DisplayHeader => string.IsNullOrWhiteSpace(CreatedAt) ? Role : $"{Role} · {CreatedAt}";
}

/// <summary>AI Agent thread decoded from <c>agents.list</c>.</summary>
public sealed record BrulionAgentThreadModel(
    string Id,
    string Title,
    string ProjectId,
    string Agent,
    string UpdatedAt,
    IReadOnlyList<BrulionAgentTurnModel> Turns)
{
    public string DisplayTitle => string.IsNullOrWhiteSpace(Title) ? Id : Title;
    public string Subtitle => $"{Agent} · {Turns.Count} turns" + (string.IsNullOrWhiteSpace(UpdatedAt) ? string.Empty : $" · {UpdatedAt}");
}

/// <summary>Code mode project decoded from <c>projects.list</c>.</summary>
public sealed record BrulionProjectModel(
    string Id,
    string Name,
    string Path,
    bool Pinned,
    string Icon,
    string DefaultAgent,
    string EnvMode,
    bool Remote)
{
    public string DisplayTitle => Pinned ? $"★ {Name}" : Name;
    public string Subtitle => string.IsNullOrWhiteSpace(DefaultAgent) ? Path : $"{Path} · {DefaultAgent}";
}

/// <summary>Extension metadata decoded from <c>extensions.list</c>.</summary>
public sealed record BrulionExtensionModel(
    string Id,
    string Name,
    string Description,
    string Path,
    string Kind,
    bool Enabled,
    bool Approved,
    bool Overridden,
    IReadOnlyList<string> Permissions)
{
    public string DisplayTitle => string.IsNullOrWhiteSpace(Name) ? Id : Name;
    public string MetaLine => $"{Kind} · {(Approved ? "approved" : "approval required")}" + (Permissions.Count > 0 ? $" · {string.Join(", ", Permissions)}" : string.Empty);
}

/// <summary>Command or view contribution decoded from <c>extensions.contributions</c>.</summary>
public sealed record BrulionExtensionContributionModel(
    string ExtId,
    string Kind,
    string Id,
    string Label)
{
    public string DisplayLabel => string.IsNullOrWhiteSpace(Label) ? Id : Label;
    public string Subtitle => $"{ExtId} · {Kind}";
}

/// <summary>PDF document inspection snapshot decoded from <c>pdf_inspect</c>.</summary>
public sealed record BrulionPdfInfoModel(
    string Path,
    string Title,
    ulong PageCount,
    ulong SizeBytes,
    bool IsAvailable,
    string ErrorCode,
    string StatusMessage)
{
    public string FormattedSize => BrulionJsonDecoders.FormatByteSize(SizeBytes);
    public string Summary => IsAvailable
        ? $"{Title} · {PageCount} pages · {FormattedSize}"
        : StatusMessage;
}

/// <summary>Rendered PDF page result decoded from <c>brulion_session_host_effect</c> (<c>pdf_render_page</c>).</summary>
public sealed record BrulionPdfRenderedPageModel(
    string Path,
    int Page,
    int Dpi,
    uint Width,
    uint Height,
    ulong ByteLen,
    string Renderer,
    string PngBase64,
    bool IsSuccess,
    string ErrorCode,
    string StatusMessage)
{
    public string FormattedSize => BrulionJsonDecoders.FormatByteSize(ByteLen);
}

/// <summary>External web viewer boundary check decoded from <c>webpicture_download</c>.</summary>
public sealed record BrulionWebViewerStatusModel(
    string Url,
    bool IsAllowed,
    string ErrorCode,
    string StatusMessage);

/// <summary>Local backup snapshot decoded from <c>backups.list</c>.</summary>
public sealed record BrulionBackupItemModel(
    string Id,
    string CreatedAt,
    ulong NoteCount,
    ulong TotalBytes,
    string ChecksumShort,
    string FilePath)
{
    public string FormattedSize => BrulionJsonDecoders.FormatByteSize(TotalBytes);
    public string Summary => $"{CreatedAt} · {NoteCount} notes · {FormattedSize}" + (string.IsNullOrWhiteSpace(ChecksumShort) ? string.Empty : $" · #{ChecksumShort}");
}

/// <summary>Structured diagnostic log entry decoded from <c>diag_get_logs</c>.</summary>
public sealed record BrulionDiagLogModel(
    ulong Seq,
    string Level,
    string Source,
    string Message)
{
    public string FormattedLine => $"[{Level.ToUpperInvariant()}] {Source}: {Message}";
}

/// <summary>Engine &amp; vault status snapshot for <c>StartView</c>.</summary>
public sealed record BrulionEngineStatusModel(
    bool Available,
    string Engine,
    ulong RpcCount,
    ulong HostCommandCount,
    string CryptoTcb,
    bool VaultOpen,
    string VaultRoot,
    ulong PageCount,
    string Language,
    string Theme,
    IReadOnlyList<string> RecentVaults);

/// <summary>Human-readable key-value row rendered for Settings sections (zero raw JSON).</summary>
public sealed record BrulionSettingsEntryModel(string Key, string Value)
{
    public string DisplayLine => string.IsNullOrWhiteSpace(Value) ? Key : $"{Key}: {Value}";
}

/// <summary>Human-readable event row rendered in the Inspector Events list (zero raw JSON).</summary>
public sealed record BrulionEventEntryModel(string Kind, string Detail)
{
    public string Summary => string.IsNullOrWhiteSpace(Detail) ? Kind : $"{Kind}: {Detail}";
}

/// <summary>
/// Resilient JSON decoders matching real Blood C-ABI RPC and <c>HostReply</c> schemas,
/// supporting nested envelopes (<c>result</c>/<c>result_json</c>/<c>data</c>),
/// <c>snake_case</c> and <c>camelCase</c> keys, Blood <c>Date</c>/<c>DateTime</c> structs,
/// Polish UTF-8 diacritics (<c>ąćęłńóśźż</c>), and empty or malformed inputs.
/// </summary>
public static class BrulionJsonDecoders
{
    public static bool TryParseUnwrapped(string? json, out JsonDocument? document, out JsonElement payload)
    {
        document = null;
        payload = default;
        if (string.IsNullOrWhiteSpace(json))
        {
            return false;
        }
        try
        {
            document = JsonDocument.Parse(json);
            JsonElement cur = document.RootElement;

            for (int depth = 0; depth < 4 && cur.ValueKind == JsonValueKind.Object; depth++)
            {
                if (TryGetStringProperty(cur, out string? nestedJsonStr, "result_json", "resultJson")
                    && !string.IsNullOrWhiteSpace(nestedJsonStr))
                {
                    JsonDocument nextDoc = JsonDocument.Parse(nestedJsonStr);
                    document.Dispose();
                    document = nextDoc;
                    cur = document.RootElement;
                    continue;
                }
                if (TryGetPropertyIgnoreCase(cur, out JsonElement resEl, "result", "data", "payload")
                    && (resEl.ValueKind == JsonValueKind.Object || resEl.ValueKind == JsonValueKind.Array))
                {
                    cur = resEl;
                    continue;
                }
                break;
            }

            payload = cur;
            return true;
        }
        catch (JsonException)
        {
            document?.Dispose();
            document = null;
            payload = default;
            return false;
        }
    }

    public static (IReadOnlyList<string> Folders, IReadOnlyList<string> Pages) DecodeTreeRaw(string? json)
    {
        if (!TryParseUnwrapped(json, out JsonDocument? doc, out JsonElement root))
        {
            return ([], []);
        }
        using (doc)
        {
            if (root.ValueKind != JsonValueKind.Object)
            {
                return ([], []);
            }
            List<string> folders = GetStringList(root, "folders");
            List<string> pages = GetStringList(root, "pages");
            return (folders, pages);
        }
    }

    public static List<BrulionTreeItemModel> BuildTreeItems(
        IReadOnlyList<string> folders,
        IReadOnlyList<string> pages,
        ISet<string>? expandedFolders = null)
    {
        var allFolders = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        foreach (string folder in folders)
        {
            string norm = NormalizeSlashPath(folder);
            if (!string.IsNullOrEmpty(norm))
            {
                AddParentFolders(norm, allFolders);
                allFolders.Add(norm);
            }
        }
        foreach (string page in pages)
        {
            string norm = NormalizeSlashPath(page);
            int slash = norm.LastIndexOf('/');
            if (slash > 0)
            {
                AddParentFolders(norm[..slash], allFolders);
            }
        }

        var childrenByFolder = new Dictionary<string, (SortedSet<string> Folders, SortedSet<string> Pages)>(StringComparer.OrdinalIgnoreCase);

        (SortedSet<string> Folders, SortedSet<string> Pages) EnsureBucket(string parentKey)
        {
            if (!childrenByFolder.TryGetValue(parentKey, out var bucket))
            {
                bucket = (new SortedSet<string>(StringComparer.OrdinalIgnoreCase), new SortedSet<string>(StringComparer.OrdinalIgnoreCase));
                childrenByFolder[parentKey] = bucket;
            }
            return bucket;
        }

        foreach (string folder in allFolders)
        {
            int slash = folder.LastIndexOf('/');
            string parent = slash > 0 ? folder[..slash] : string.Empty;
            EnsureBucket(parent).Folders.Add(folder);
        }
        foreach (string page in pages)
        {
            string norm = NormalizeSlashPath(page);
            if (string.IsNullOrEmpty(norm))
            {
                continue;
            }
            int slash = norm.LastIndexOf('/');
            string parent = slash > 0 ? norm[..slash] : string.Empty;
            EnsureBucket(parent).Pages.Add(norm);
        }

        var items = new List<BrulionTreeItemModel>();
        void Emit(string parentKey, int depth)
        {
            if (!childrenByFolder.TryGetValue(parentKey, out var bucket))
            {
                return;
            }
            foreach (string folderPath in bucket.Folders)
            {
                string name = BaseName(folderPath);
                string parent = ParentFolder(folderPath);
                bool expanded = expandedFolders is null || expandedFolders.Contains(folderPath);
                items.Add(new BrulionTreeItemModel(
                    Id: $"folder:{folderPath}",
                    Name: name,
                    Path: folderPath,
                    Folder: parent,
                    Depth: depth,
                    IsFolder: true,
                    IsExpanded: expanded,
                    Glyph: expanded ? "▾" : "▸",
                    AutomationId: $"tree.folder.{SanitizeId(folderPath)}"));
                if (expanded)
                {
                    Emit(folderPath, depth + 1);
                }
            }
            foreach (string pagePath in bucket.Pages)
            {
                string fileName = BaseName(pagePath);
                string displayName = fileName.EndsWith(".md", StringComparison.OrdinalIgnoreCase)
                    ? fileName[..^3]
                    : fileName;
                string parent = ParentFolder(pagePath);
                items.Add(new BrulionTreeItemModel(
                    Id: $"page:{pagePath}",
                    Name: displayName,
                    Path: pagePath,
                    Folder: parent,
                    Depth: depth,
                    IsFolder: false,
                    IsExpanded: false,
                    Glyph: "•",
                    AutomationId: $"tree.page.{SanitizeId(pagePath)}"));
            }
        }

        Emit(string.Empty, 0);
        return items;
    }

    public static List<BrulionTaskItemModel> DecodeTasks(string? json)
    {
        var list = new List<BrulionTaskItemModel>();
        if (!TryParseUnwrapped(json, out JsonDocument? doc, out JsonElement root))
        {
            return list;
        }
        using (doc)
        {
            if (!TryGetArray(root, out JsonElement arr, "tasks", "items"))
            {
                return list;
            }
            foreach (JsonElement el in arr.EnumerateArray())
            {
                if (el.ValueKind != JsonValueKind.Object)
                {
                    continue;
                }
                string path = GetString(el, "path", "pageId", "page_id");
                ulong lineIdx = GetUInt64(el, "line_idx", "lineIdx");
                string text = GetString(el, "text", "title", "line");
                string status = GetEnumOrString(el, "status");
                bool isDone = GetBool(el, "done", "completed")
                    || string.Equals(status, "Done", StringComparison.OrdinalIgnoreCase)
                    || string.Equals(status, "Completed", StringComparison.OrdinalIgnoreCase)
                    || status.Contains("Done", StringComparison.OrdinalIgnoreCase);
                string priority = GetEnumOrString(el, "priority");
                string due = FormatDateProperty(el, "due", "due_date", "dueDate");
                list.Add(new BrulionTaskItemModel(path, lineIdx, text, status, isDone, priority, due));
            }
        }
        return list;
    }

    public static List<BrulionPageMetaModel> DecodeAllPages(string? json)
    {
        var list = new List<BrulionPageMetaModel>();
        if (!TryParseUnwrapped(json, out JsonDocument? doc, out JsonElement root))
        {
            return list;
        }
        using (doc)
        {
            if (!TryGetArray(root, out JsonElement arr, "pages", "items"))
            {
                return list;
            }
            foreach (JsonElement el in arr.EnumerateArray())
            {
                if (el.ValueKind != JsonValueKind.Object)
                {
                    continue;
                }
                string path = GetString(el, "path", "id");
                if (string.IsNullOrWhiteSpace(path))
                {
                    continue;
                }
                string title = GetString(el, "title", "name");
                string folder = GetString(el, "folder");
                bool favorite = GetBool(el, "favorite", "isFavorite", "is_favorite");
                List<string> tags = GetStringList(el, "tags");
                ulong words = GetUInt64(el, "word_count", "wordCount");
                ulong tasks = GetUInt64(el, "task_count", "taskCount");
                ulong links = GetUInt64(el, "link_count", "linkCount");
                list.Add(new BrulionPageMetaModel(path, string.IsNullOrWhiteSpace(title) ? BaseName(path) : title, folder, favorite, tags, words, tasks, links));
            }
        }
        return list;
    }

    public static List<BrulionSearchHitModel> DecodeSearchHits(string? json)
    {
        var list = new List<BrulionSearchHitModel>();
        if (!TryParseUnwrapped(json, out JsonDocument? doc, out JsonElement root))
        {
            return list;
        }
        using (doc)
        {
            if (!TryGetArray(root, out JsonElement arr, "hits", "results", "items"))
            {
                return list;
            }
            foreach (JsonElement el in arr.EnumerateArray())
            {
                if (el.ValueKind != JsonValueKind.Object)
                {
                    continue;
                }
                string path = GetString(el, "path", "pageId", "page_id", "id");
                if (string.IsNullOrWhiteSpace(path))
                {
                    continue;
                }
                string title = GetString(el, "title", "name");
                ulong score = GetUInt64(el, "score");
                string snippet = GetString(el, "snippet", "preview", "text");
                list.Add(new BrulionSearchHitModel(path, string.IsNullOrWhiteSpace(title) ? BaseName(path) : title, score, snippet));
            }
        }
        return list;
    }

    public static List<BrulionTagItemModel> DecodeTags(string? json)
    {
        var list = new List<BrulionTagItemModel>();
        if (!TryParseUnwrapped(json, out JsonDocument? doc, out JsonElement root))
        {
            return list;
        }
        using (doc)
        {
            if (!TryGetArray(root, out JsonElement arr, "tags", "items"))
            {
                return list;
            }
            foreach (JsonElement el in arr.EnumerateArray())
            {
                if (el.ValueKind == JsonValueKind.String)
                {
                    string s = el.GetString() ?? string.Empty;
                    if (!string.IsNullOrWhiteSpace(s))
                    {
                        list.Add(new BrulionTagItemModel(s, 0, string.Empty, []));
                    }
                    continue;
                }
                if (el.ValueKind != JsonValueKind.Object)
                {
                    continue;
                }
                string tag = GetString(el, "tag", "name");
                if (string.IsNullOrWhiteSpace(tag))
                {
                    continue;
                }
                List<string> pageIds = GetStringList(el, "page_ids", "pageIds", "pages");
                ulong count = GetUInt64(el, "page_count", "pageCount", "count");
                if (count == 0 && pageIds.Count > 0)
                {
                    count = (ulong)pageIds.Count;
                }
                string parent = GetString(el, "parent");
                list.Add(new BrulionTagItemModel(tag, count, parent, pageIds));
            }
        }
        return list;
    }

    public static List<BrulionCalendarItemModel> DecodeCalendarItems(string? json)
    {
        var list = new List<BrulionCalendarItemModel>();
        if (!TryParseUnwrapped(json, out JsonDocument? doc, out JsonElement root))
        {
            return list;
        }
        using (doc)
        {
            if (!TryGetArray(root, out JsonElement arr, "items", "events", "days"))
            {
                return list;
            }
            foreach (JsonElement el in arr.EnumerateArray())
            {
                if (el.ValueKind != JsonValueKind.Object)
                {
                    continue;
                }
                string date = FormatDateProperty(el, "date");
                string kind = GetString(el, "kind", "type");
                string title = GetString(el, "title", "summary", "text");
                string path = GetString(el, "path", "pageId", "page_id");
                ulong lineIdx = GetUInt64(el, "line_idx", "lineIdx");
                list.Add(new BrulionCalendarItemModel(date, kind, title, path, lineIdx));
            }
        }
        return list;
    }

    public static List<BrulionFlashcardModel> DecodeFlashcards(string? json)
    {
        var list = new List<BrulionFlashcardModel>();
        if (!TryParseUnwrapped(json, out JsonDocument? doc, out JsonElement root))
        {
            return list;
        }
        using (doc)
        {
            if (!TryGetArray(root, out JsonElement arr, "cards", "due", "items"))
            {
                return list;
            }
            foreach (JsonElement el in arr.EnumerateArray())
            {
                if (el.ValueKind != JsonValueKind.Object)
                {
                    continue;
                }
                string id = GetString(el, "id", "card_id", "cardId");
                string kind = GetEnumOrString(el, "kind");
                string question = GetString(el, "question", "front");
                string answer = GetString(el, "answer", "back");
                string deck = GetString(el, "deck");
                string path = GetString(el, "path");
                ulong line = GetUInt64(el, "line");
                string dueDate = string.Empty;
                string state = string.Empty;
                if (TryGetPropertyIgnoreCase(el, out JsonElement cardObj, "card") && cardObj.ValueKind == JsonValueKind.Object)
                {
                    dueDate = FormatDateProperty(cardObj, "due", "due_date", "dueDate");
                    state = GetEnumOrString(cardObj, "state");
                }
                else
                {
                    dueDate = FormatDateProperty(el, "due", "due_date", "dueDate");
                    state = GetEnumOrString(el, "state");
                }
                if (string.IsNullOrWhiteSpace(id) && string.IsNullOrWhiteSpace(question))
                {
                    continue;
                }
                list.Add(new BrulionFlashcardModel(id, kind, question, answer, deck, path, line, dueDate, state));
            }
        }
        return list;
    }

    public static List<BrulionHabitSummaryModel> DecodeHabits(string? json)
    {
        var list = new List<BrulionHabitSummaryModel>();
        if (!TryParseUnwrapped(json, out JsonDocument? doc, out JsonElement root))
        {
            return list;
        }
        using (doc)
        {
            if (!TryGetArray(root, out JsonElement arr, "summaries", "habits", "items"))
            {
                return list;
            }
            foreach (JsonElement el in arr.EnumerateArray())
            {
                if (el.ValueKind != JsonValueKind.Object)
                {
                    continue;
                }
                string name = GetString(el, "name", "title");
                if (string.IsNullOrWhiteSpace(name))
                {
                    continue;
                }
                string schedule = GetString(el, "schedule");
                if (string.IsNullOrWhiteSpace(schedule))
                {
                    schedule = "daily";
                }
                ulong total = GetUInt64(el, "total_checks", "totalChecks");
                ulong current = GetUInt64(el, "current_streak", "currentStreak");
                ulong longest = GetUInt64(el, "longest_streak", "longestStreak");
                list.Add(new BrulionHabitSummaryModel(name, schedule, total, current, longest));
            }
        }
        return list;
    }

    public static BrulionGymSummaryModel DecodeGymSummary(string? json)
    {
        if (!TryParseUnwrapped(json, out JsonDocument? doc, out JsonElement root))
        {
            return new BrulionGymSummaryModel(0, 0, null, string.Empty, null, [], []);
        }
        using (doc)
        {
            if (root.ValueKind != JsonValueKind.Object)
            {
                return new BrulionGymSummaryModel(0, 0, null, string.Empty, null, [], []);
            }
            ulong sessions = GetUInt64(root, "session_count", "sessionCount");
            double tonnage = GetDouble(root, "total_tonnage_kg", "totalTonnageKg");
            double? latestWeight = null;
            string latestWeightDate = string.Empty;
            double? avg7d = null;
            if (TryGetPropertyIgnoreCase(root, out JsonElement wt, "weight_trend", "weightTrend") && wt.ValueKind == JsonValueKind.Object)
            {
                latestWeight = GetNullableDouble(wt, "latest_kg", "latestKg");
                latestWeightDate = FormatDateProperty(wt, "latest_date", "latestDate");
                avg7d = GetNullableDouble(wt, "moving_avg_7d_kg", "movingAvg7dKg");
            }
            var volume = new List<BrulionMuscleVolumeModel>();
            if (TryGetPropertyIgnoreCase(root, out JsonElement volArr, "muscle_volume", "muscleVolume") && volArr.ValueKind == JsonValueKind.Array)
            {
                foreach (JsonElement el in volArr.EnumerateArray())
                {
                    if (el.ValueKind != JsonValueKind.Object) continue;
                    volume.Add(new BrulionMuscleVolumeModel(
                        GetString(el, "week_label", "weekLabel"),
                        GetEnumOrString(el, "muscle"),
                        GetDouble(el, "effective_sets", "effectiveSets"),
                        GetDouble(el, "tonnage_kg", "tonnageKg")));
                }
            }
            var prs = new List<BrulionExercisePrModel>();
            if (TryGetPropertyIgnoreCase(root, out JsonElement prArr, "personal_records", "personalRecords") && prArr.ValueKind == JsonValueKind.Array)
            {
                foreach (JsonElement el in prArr.EnumerateArray())
                {
                    if (el.ValueKind != JsonValueKind.Object) continue;
                    string exName = GetString(el, "exercise_name", "exerciseName", "exercise");
                    if (string.IsNullOrWhiteSpace(exName)) continue;
                    prs.Add(new BrulionExercisePrModel(
                        exName,
                        GetDouble(el, "max_weight_kg", "maxWeightKg"),
                        FormatDateProperty(el, "max_weight_date", "maxWeightDate"),
                        GetDouble(el, "max_e1rm_kg", "maxE1rmKg"),
                        GetUInt64(el, "max_e1rm_reps", "maxE1rmReps")));
                }
            }
            return new BrulionGymSummaryModel(sessions, tonnage, latestWeight, latestWeightDate, avg7d, volume, prs);
        }
    }

    public static List<BrulionCanvasSummaryModel> DecodeCanvasList(string? json)
    {
        var list = new List<BrulionCanvasSummaryModel>();
        if (!TryParseUnwrapped(json, out JsonDocument? doc, out JsonElement root))
        {
            return list;
        }
        using (doc)
        {
            if (!TryGetArray(root, out JsonElement arr, "canvases", "files", "items"))
            {
                return list;
            }
            foreach (JsonElement el in arr.EnumerateArray())
            {
                string path = el.ValueKind == JsonValueKind.String
                    ? el.GetString() ?? string.Empty
                    : el.ValueKind == JsonValueKind.Object
                        ? GetString(el, "path", "file", "id")
                        : string.Empty;
                if (!string.IsNullOrWhiteSpace(path))
                {
                    string name = BaseName(path);
                    list.Add(new BrulionCanvasSummaryModel(path, name));
                }
            }
        }
        return list;
    }

    public static BrulionCanvasDocModel DecodeCanvasDoc(string path, string? json)
    {
        if (!TryParseUnwrapped(json, out JsonDocument? doc, out JsonElement root))
        {
            return new BrulionCanvasDocModel(path, [], []);
        }
        using (doc)
        {
            if (root.ValueKind != JsonValueKind.Object)
            {
                return new BrulionCanvasDocModel(path, [], []);
            }
            var nodes = new List<BrulionCanvasNodeModel>();
            if (TryGetPropertyIgnoreCase(root, out JsonElement nodesArr, "nodes") && nodesArr.ValueKind == JsonValueKind.Array)
            {
                foreach (JsonElement el in nodesArr.EnumerateArray())
                {
                    if (el.ValueKind != JsonValueKind.Object) continue;
                    string id = GetString(el, "id");
                    string kind = GetEnumOrString(el, "kind", "type");
                    string label = GetString(el, "text", "label", "url");
                    string file = GetString(el, "file");
                    nodes.Add(new BrulionCanvasNodeModel(
                        id,
                        string.IsNullOrWhiteSpace(kind) ? "node" : kind,
                        label,
                        file,
                        GetDouble(el, "x"),
                        GetDouble(el, "y"),
                        GetDouble(el, "width"),
                        GetDouble(el, "height")));
                }
            }
            var edges = new List<BrulionCanvasEdgeModel>();
            if (TryGetPropertyIgnoreCase(root, out JsonElement edgesArr, "edges") && edgesArr.ValueKind == JsonValueKind.Array)
            {
                foreach (JsonElement el in edgesArr.EnumerateArray())
                {
                    if (el.ValueKind != JsonValueKind.Object) continue;
                    edges.Add(new BrulionCanvasEdgeModel(
                        GetString(el, "id"),
                        GetString(el, "from_node", "fromNode"),
                        GetString(el, "to_node", "toNode"),
                        GetString(el, "label")));
                }
            }
            return new BrulionCanvasDocModel(path, nodes, edges);
        }
    }

    public static List<BrulionBaseSummaryModel> DecodeBasesList(string? json)
    {
        var list = new List<BrulionBaseSummaryModel>();
        if (!TryParseUnwrapped(json, out JsonDocument? doc, out JsonElement root))
        {
            return list;
        }
        using (doc)
        {
            if (!TryGetArray(root, out JsonElement arr, "bases", "files", "items"))
            {
                return list;
            }
            foreach (JsonElement el in arr.EnumerateArray())
            {
                string path = el.ValueKind == JsonValueKind.String
                    ? el.GetString() ?? string.Empty
                    : el.ValueKind == JsonValueKind.Object
                        ? GetString(el, "path", "file", "id")
                        : string.Empty;
                if (!string.IsNullOrWhiteSpace(path))
                {
                    list.Add(new BrulionBaseSummaryModel(path, BaseName(path)));
                }
            }
        }
        return list;
    }

    public static BrulionBaseResultModel DecodeBaseResult(string path, string? json)
    {
        if (!TryParseUnwrapped(json, out JsonDocument? doc, out JsonElement root))
        {
            return new BrulionBaseResultModel(path, string.Empty, string.Empty, string.Empty, 0, [], []);
        }
        using (doc)
        {
            if (root.ValueKind != JsonValueKind.Object)
            {
                return new BrulionBaseResultModel(path, string.Empty, string.Empty, string.Empty, 0, [], []);
            }
            string viewName = GetString(root, "view_name", "viewName");
            string viewType = GetEnumOrString(root, "view_type", "viewType");
            string notice = GetString(root, "notice");
            ulong total = GetUInt64(root, "total_matched", "totalMatched");
            var cols = new List<BrulionBaseColumnModel>();
            if (TryGetPropertyIgnoreCase(root, out JsonElement colsArr, "columns") && colsArr.ValueKind == JsonValueKind.Array)
            {
                foreach (JsonElement el in colsArr.EnumerateArray())
                {
                    if (el.ValueKind != JsonValueKind.Object) continue;
                    cols.Add(new BrulionBaseColumnModel(
                        GetString(el, "id"),
                        GetString(el, "label", "name"),
                        GetBool(el, "is_formula", "isFormula")));
                }
            }
            var rows = new List<BrulionBaseRowModel>();
            if (TryGetPropertyIgnoreCase(root, out JsonElement rowsArr, "rows") && rowsArr.ValueKind == JsonValueKind.Array)
            {
                foreach (JsonElement el in rowsArr.EnumerateArray())
                {
                    if (el.ValueKind != JsonValueKind.Object) continue;
                    string rPath = GetString(el, "path");
                    string rTitle = GetString(el, "title");
                    string rFolder = GetString(el, "folder");
                    var cells = new List<string>();
                    if (TryGetPropertyIgnoreCase(el, out JsonElement cellsArr, "cells") && cellsArr.ValueKind == JsonValueKind.Array)
                    {
                        foreach (JsonElement c in cellsArr.EnumerateArray())
                        {
                            if (c.ValueKind == JsonValueKind.Object)
                            {
                                cells.Add(GetString(c, "display", "value"));
                            }
                            else if (c.ValueKind == JsonValueKind.String)
                            {
                                cells.Add(c.GetString() ?? string.Empty);
                            }
                        }
                    }
                    rows.Add(new BrulionBaseRowModel(rPath, string.IsNullOrWhiteSpace(rTitle) ? BaseName(rPath) : rTitle, rFolder, cells));
                }
            }
            return new BrulionBaseResultModel(path, viewName, viewType, notice, total, cols, rows);
        }
    }

    public static (IReadOnlyList<BrulionBaseColumnModel> Columns, List<BrulionBaseEditableRowModel> Rows) DecodeBaseEditableTable(string? json)
    {
        if (!TryParseUnwrapped(json, out JsonDocument? doc, out JsonElement root) || root.ValueKind != JsonValueKind.Object)
        {
            return ([], []);
        }
        using (doc)
        {
            var cols = new List<BrulionBaseColumnModel>();
            var colIds = new List<string>();
            if (TryGetPropertyIgnoreCase(root, out JsonElement colsArr, "columns") && colsArr.ValueKind == JsonValueKind.Array)
            {
                foreach (JsonElement el in colsArr.EnumerateArray())
                {
                    if (el.ValueKind != JsonValueKind.Object) continue;
                    string colId = GetString(el, "id");
                    string colLabel = GetString(el, "label", "name");
                    bool isFormula = GetBool(el, "is_formula", "isFormula");
                    cols.Add(new BrulionBaseColumnModel(colId, string.IsNullOrWhiteSpace(colLabel) ? colId : colLabel, isFormula));
                    if (!string.IsNullOrWhiteSpace(colId))
                    {
                        colIds.Add(colId);
                    }
                }
            }

            var rows = new List<BrulionBaseEditableRowModel>();
            if (TryGetPropertyIgnoreCase(root, out JsonElement rowsArr, "rows") && rowsArr.ValueKind == JsonValueKind.Array)
            {
                foreach (JsonElement el in rowsArr.EnumerateArray())
                {
                    if (el.ValueKind != JsonValueKind.Object) continue;
                    string rPath = GetString(el, "path");
                    string rTitle = GetString(el, "title");
                    string rFolder = GetString(el, "folder");
                    var cellMap = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);

                    if (TryGetPropertyIgnoreCase(el, out JsonElement cellsArr, "cells") && cellsArr.ValueKind == JsonValueKind.Array)
                    {
                        int cellIdx = 0;
                        foreach (JsonElement c in cellsArr.EnumerateArray())
                        {
                            string colId = cellIdx < colIds.Count ? colIds[cellIdx] : string.Empty;
                            string val = string.Empty;
                            if (c.ValueKind == JsonValueKind.Object)
                            {
                                string explicitCol = GetString(c, "column_id", "columnId");
                                if (!string.IsNullOrWhiteSpace(explicitCol))
                                {
                                    colId = explicitCol;
                                }
                                val = GetString(c, "display", "value");
                            }
                            else if (c.ValueKind == JsonValueKind.String)
                            {
                                val = c.GetString() ?? string.Empty;
                            }
                            if (!string.IsNullOrWhiteSpace(colId))
                            {
                                cellMap[colId] = val;
                            }
                            cellIdx++;
                        }
                    }

                    rows.Add(new BrulionBaseEditableRowModel(
                        rPath,
                        string.IsNullOrWhiteSpace(rTitle) ? BaseName(rPath) : rTitle,
                        rFolder,
                        cellMap,
                        colIds));
                }
            }

            return (cols, rows);
        }
    }

    public static string BuildBaseYaml(
        string viewName,
        string viewType,
        IReadOnlyList<BrulionBaseColumnModel> columns,
        string sortColumnId = "",
        bool sortDescending = false)
    {
        var sb = new System.Text.StringBuilder();
        string safeName = string.IsNullOrWhiteSpace(viewName) ? "Table" : viewName.Trim();
        string safeType = string.IsNullOrWhiteSpace(viewType) ? "table" : viewType.Trim().ToLowerInvariant();
        if (safeType is not ("table" or "cards" or "list" or "map"))
        {
            safeType = "table";
        }
        sb.Append("views:\n");
        sb.Append("  - type: ").Append(safeType).Append('\n');
        sb.Append("    name: ").Append(QuoteYamlScalar(safeName)).Append('\n');
        if (columns.Count > 0)
        {
            sb.Append("    order:\n");
            foreach (BrulionBaseColumnModel col in columns)
            {
                if (!string.IsNullOrWhiteSpace(col.Id))
                {
                    sb.Append("      - ").Append(QuoteYamlScalar(col.Id)).Append('\n');
                }
            }
        }
        else
        {
            sb.Append("    order:\n      - file.name\n");
        }
        if (!string.IsNullOrWhiteSpace(sortColumnId))
        {
            sb.Append("    sort:\n");
            sb.Append("      - property: ").Append(QuoteYamlScalar(sortColumnId.Trim())).Append('\n');
            sb.Append("        direction: ").Append(sortDescending ? "DESC" : "ASC").Append('\n');
        }
        return sb.ToString();
    }

    private static string QuoteYamlScalar(string value)
    {
        if (string.IsNullOrEmpty(value))
        {
            return "\"\"";
        }
        bool needsQuote = value.Contains(':')
            || value.Contains('#')
            || value.Contains('\n')
            || value.Contains('\r')
            || value.Contains('"')
            || value.Contains('\'')
            || value.Contains('[')
            || value.Contains(']')
            || value.StartsWith(' ')
            || value.EndsWith(' ');
        if (!needsQuote)
        {
            return value;
        }
        string escaped = value
            .Replace("\\", "\\\\", StringComparison.Ordinal)
            .Replace("\"", "\\\"", StringComparison.Ordinal)
            .Replace("\r", string.Empty, StringComparison.Ordinal)
            .Replace("\n", "\\n", StringComparison.Ordinal);
        return $"\"{escaped}\"";
    }

    public static BrulionGraphDataModel DecodeGraphData(string? json)
    {
        if (!TryParseUnwrapped(json, out JsonDocument? doc, out JsonElement root))
        {
            return new BrulionGraphDataModel([], []);
        }
        using (doc)
        {
            if (root.ValueKind != JsonValueKind.Object)
            {
                return new BrulionGraphDataModel([], []);
            }
            var nodes = new List<BrulionGraphNodeModel>();
            if (TryGetPropertyIgnoreCase(root, out JsonElement nodesArr, "nodes") && nodesArr.ValueKind == JsonValueKind.Array)
            {
                foreach (JsonElement el in nodesArr.EnumerateArray())
                {
                    if (el.ValueKind != JsonValueKind.Object) continue;
                    string id = GetString(el, "id", "path");
                    if (string.IsNullOrWhiteSpace(id)) continue;
                    string title = GetString(el, "title", "label", "name");
                    ulong deg = GetUInt64(el, "degree");
                    nodes.Add(new BrulionGraphNodeModel(id, string.IsNullOrWhiteSpace(title) ? BaseName(id) : title, deg));
                }
            }
            var edges = new List<BrulionGraphEdgeModel>();
            if (TryGetPropertyIgnoreCase(root, out JsonElement edgesArr, "edges") && edgesArr.ValueKind == JsonValueKind.Array)
            {
                foreach (JsonElement el in edgesArr.EnumerateArray())
                {
                    if (el.ValueKind != JsonValueKind.Object) continue;
                    string src = GetString(el, "source", "from");
                    string dst = GetString(el, "target", "to");
                    if (!string.IsNullOrWhiteSpace(src) || !string.IsNullOrWhiteSpace(dst))
                    {
                        edges.Add(new BrulionGraphEdgeModel(src, dst));
                    }
                }
            }
            return new BrulionGraphDataModel(nodes, edges);
        }
    }

    public static List<BrulionAttachmentModel> DecodeAttachments(string? json)
    {
        var list = new List<BrulionAttachmentModel>();
        if (!TryParseUnwrapped(json, out JsonDocument? doc, out JsonElement root))
        {
            return list;
        }
        using (doc)
        {
            if (!TryGetArray(root, out JsonElement arr, "attachments", "items"))
            {
                return list;
            }
            foreach (JsonElement el in arr.EnumerateArray())
            {
                if (el.ValueKind != JsonValueKind.Object) continue;
                string rel = GetString(el, "rel_path", "relPath", "path");
                string fileName = GetString(el, "file_name", "fileName", "name");
                if (string.IsNullOrWhiteSpace(fileName))
                {
                    fileName = BaseName(rel);
                }
                string ext = GetString(el, "extension", "ext");
                ulong size = GetUInt64(el, "size_bytes", "sizeBytes", "size");
                List<string> refs = GetStringList(el, "referenced_by", "referencedBy");
                list.Add(new BrulionAttachmentModel(rel, fileName, ext, size, refs));
            }
        }
        return list;
    }

    public static List<BrulionAgentThreadModel> DecodeAgentThreads(string? json)
    {
        var list = new List<BrulionAgentThreadModel>();
        if (!TryParseUnwrapped(json, out JsonDocument? doc, out JsonElement root))
        {
            return list;
        }
        using (doc)
        {
            if (!TryGetArray(root, out JsonElement arr, "threads", "items"))
            {
                return list;
            }
            foreach (JsonElement el in arr.EnumerateArray())
            {
                if (el.ValueKind != JsonValueKind.Object) continue;
                string id = GetString(el, "id", "thread_id", "threadId");
                string title = GetString(el, "title");
                string projectId = GetString(el, "project_id", "projectId");
                string agent = GetString(el, "agent");
                string updatedAt = GetString(el, "updated_at", "updatedAt");
                var turns = new List<BrulionAgentTurnModel>();
                if (TryGetPropertyIgnoreCase(el, out JsonElement turnsArr, "turns") && turnsArr.ValueKind == JsonValueKind.Array)
                {
                    foreach (JsonElement t in turnsArr.EnumerateArray())
                    {
                        if (t.ValueKind != JsonValueKind.Object) continue;
                        turns.Add(new BrulionAgentTurnModel(
                            GetString(t, "id"),
                            GetString(t, "role"),
                            GetString(t, "content", "text"),
                            GetString(t, "created_at", "createdAt"),
                            GetString(t, "status")));
                    }
                }
                list.Add(new BrulionAgentThreadModel(id, title, projectId, string.IsNullOrWhiteSpace(agent) ? "assistant" : agent, updatedAt, turns));
            }
        }
        return list;
    }

    public static List<BrulionProjectModel> DecodeProjects(string? json)
    {
        var list = new List<BrulionProjectModel>();
        if (!TryParseUnwrapped(json, out JsonDocument? doc, out JsonElement root))
        {
            return list;
        }
        using (doc)
        {
            if (!TryGetArray(root, out JsonElement arr, "projects", "items"))
            {
                return list;
            }
            foreach (JsonElement el in arr.EnumerateArray())
            {
                if (el.ValueKind != JsonValueKind.Object) continue;
                string id = GetString(el, "id");
                string name = GetString(el, "name", "title");
                string path = GetString(el, "path");
                bool pinned = GetBool(el, "pinned");
                string icon = GetString(el, "icon");
                string agent = GetString(el, "default_agent", "defaultAgent");
                string envMode = GetString(el, "env_mode", "envMode");
                bool remote = GetBool(el, "remote");
                list.Add(new BrulionProjectModel(id, string.IsNullOrWhiteSpace(name) ? BaseName(path) : name, path, pinned, icon, agent, envMode, remote));
            }
        }
        return list;
    }

    public static List<BrulionExtensionModel> DecodeExtensions(string? json)
    {
        var list = new List<BrulionExtensionModel>();
        if (!TryParseUnwrapped(json, out JsonDocument? doc, out JsonElement root))
        {
            return list;
        }
        using (doc)
        {
            if (!TryGetArray(root, out JsonElement arr, "extensions", "items"))
            {
                return list;
            }
            foreach (JsonElement el in arr.EnumerateArray())
            {
                if (el.ValueKind != JsonValueKind.Object) continue;
                string id = GetString(el, "id");
                if (string.IsNullOrWhiteSpace(id)) continue;
                list.Add(new BrulionExtensionModel(
                    id,
                    GetString(el, "name", "title"),
                    GetString(el, "description"),
                    GetString(el, "path"),
                    GetEnumOrString(el, "kind"),
                    GetBool(el, "enabled"),
                    GetBool(el, "approved"),
                    GetBool(el, "overridden"),
                    GetStringList(el, "declared_permissions", "declaredPermissions", "permissions")));
            }
        }
        return list;
    }

    public static List<BrulionExtensionContributionModel> DecodeExtensionContributions(string? json)
    {
        var list = new List<BrulionExtensionContributionModel>();
        if (!TryParseUnwrapped(json, out JsonDocument? doc, out JsonElement root))
        {
            return list;
        }
        using (doc)
        {
            if (!TryGetArray(root, out JsonElement arr, "contributions", "items"))
            {
                return list;
            }
            foreach (JsonElement el in arr.EnumerateArray())
            {
                if (el.ValueKind != JsonValueKind.Object) continue;
                list.Add(new BrulionExtensionContributionModel(
                    GetString(el, "ext_id", "extId"),
                    GetString(el, "kind", "type"),
                    GetString(el, "id"),
                    GetString(el, "label", "title", "name")));
            }
        }
        return list;
    }

    public static BrulionPdfInfoModel DecodePdfInfo(string path, BrulionRpcResponse resp)
    {
        if (!resp.IsOk)
        {
            string code = resp.ExtractErrorCode() ?? resp.Status.ToString();
            string msg = resp.ExtractErrorMessage() ?? "PDF inspection is unavailable for this document.";
            return new BrulionPdfInfoModel(path, BaseName(path), 0, 0, false, code, msg);
        }
        if (!TryParseUnwrapped(resp.Json, out JsonDocument? doc, out JsonElement root) || root.ValueKind != JsonValueKind.Object)
        {
            return new BrulionPdfInfoModel(path, BaseName(path), 0, 0, true, string.Empty, "PDF ready");
        }
        using (doc)
        {
            string resolvedPath = GetString(root, "path");
            if (string.IsNullOrWhiteSpace(resolvedPath)) resolvedPath = path;
            string title = GetString(root, "title");
            if (string.IsNullOrWhiteSpace(title)) title = BaseName(resolvedPath);
            ulong pages = GetUInt64(root, "page_count", "pageCount", "pages");
            ulong bytes = GetUInt64(root, "size_bytes", "sizeBytes", "bytes");
            bool exists = !TryGetPropertyIgnoreCase(root, out JsonElement exEl, "exists") || exEl.ValueKind != JsonValueKind.False;
            string msg = exists ? $"PDF metadata loaded ({pages} pages)" : "PDF file not found in notebook.";
            return new BrulionPdfInfoModel(resolvedPath, title, pages, bytes, exists, exists ? string.Empty : "not_found", msg);
        }
    }

    public static BrulionPdfRenderedPageModel DecodePdfRenderedPage(
        string path,
        int page,
        int dpi,
        BrulionRpcResponse resp,
        string? locale = "en")
    {
        string loc = BrulionRegistries.NormalizeLocale(locale);
        if (!resp.IsOk)
        {
            string code = resp.ExtractErrorCode() ?? resp.Status.ToString();
            string rawMsg = resp.ExtractErrorMessage() ?? string.Empty;
            string localized = FormatPdfRenderErrorMessage(code, rawMsg, loc);
            return new BrulionPdfRenderedPageModel(
                path, page, dpi, 0, 0, 0, string.Empty, string.Empty, false, code, localized);
        }

        if (!TryParseUnwrapped(resp.Json, out JsonDocument? doc, out JsonElement root) || root.ValueKind != JsonValueKind.Object)
        {
            string msg = FormatPdfRenderErrorMessage("invalid_png_output", "Empty or malformed PDF render payload.", loc);
            return new BrulionPdfRenderedPageModel(
                path, page, dpi, 0, 0, 0, string.Empty, string.Empty, false, "invalid_png_output", msg);
        }

        using (doc)
        {
            // Check nested ok=false inside JSON envelope
            if (TryGetPropertyIgnoreCase(root, out JsonElement okEl, "ok") && okEl.ValueKind == JsonValueKind.False)
            {
                string code = GetString(root, "error_code", "code");
                if (string.IsNullOrWhiteSpace(code)) code = "host_pdf_renderer_unavailable";
                string rawMsg = GetString(root, "error_message", "message");
                string localized = FormatPdfRenderErrorMessage(code, rawMsg, loc);
                return new BrulionPdfRenderedPageModel(
                    path, page, dpi, 0, 0, 0, string.Empty, string.Empty, false, code, localized);
            }

            string pngBase64 = GetString(root, "pngBase64", "png_base64");
            string renderer = GetString(root, "renderer");
            uint width = (uint)GetUInt64(root, "width");
            uint height = (uint)GetUInt64(root, "height");
            ulong byteLen = GetUInt64(root, "byteLen", "byte_len");
            int renderedPage = (int)GetUInt64(root, "page");
            int renderedDpi = (int)GetUInt64(root, "dpi");
            if (renderedPage <= 0) renderedPage = page;
            if (renderedDpi <= 0) renderedDpi = dpi;

            if (!IsValidPngBase64(pngBase64, out int decodedLen))
            {
                string msg = FormatPdfRenderErrorMessage("invalid_png_output", "Renderer did not return a valid PNG image.", loc);
                return new BrulionPdfRenderedPageModel(
                    path, renderedPage, renderedDpi, 0, 0, 0, renderer, string.Empty, false, "invalid_png_output", msg);
            }

            if (byteLen == 0)
            {
                byteLen = (ulong)decodedLen;
            }
            string okMsg = loc switch
            {
                "pl" => $"Wyrenderowano stronę {renderedPage} ({width}×{height}, {renderedDpi} DPI, {renderer}).",
                "de" => $"Seite {renderedPage} gerendert ({width}×{height}, {renderedDpi} DPI, {renderer}).",
                _ => $"Rendered page {renderedPage} ({width}×{height}, {renderedDpi} DPI, {renderer}).",
            };
            return new BrulionPdfRenderedPageModel(
                path, renderedPage, renderedDpi, width, height, byteLen, renderer, pngBase64, true, string.Empty, okMsg);
        }
    }

    public static string FormatPdfRenderErrorMessage(string errorCode, string rawMessage, string? locale)
    {
        string loc = BrulionRegistries.NormalizeLocale(locale);
        return errorCode switch
        {
            "host_pdf_codec_required" => loc switch
            {
                "pl" => "Renderowanie stron PDF wymaga podłączonego modułu Rust FFI z obsługą kodeka PDF (host_pdf_codec_required).",
                "de" => "Das Rendern von PDF-Seiten erfordert das verbundene Rust-FFI mit PDF-Codec (host_pdf_codec_required).",
                _ => "PDF page rendering requires an attached Rust FFI runtime with PDF codec support (host_pdf_codec_required).",
            },
            "host_pdf_renderer_unavailable" => loc switch
            {
                "pl" => "Brak renderera PDF (pdftoppm / mutool) w systemie — podłącz natywny silnik PDF lub zainstaluj poppler-utils / mupdf-tools.",
                "de" => "Kein PDF-Renderer (pdftoppm / mutool) verfügbar — nativen PDF-Renderer einbinden oder poppler-utils / mupdf-tools installieren.",
                _ => "No PDF renderer (pdftoppm / mutool) is available — attach a native PDF renderer or install poppler-utils / mupdf-tools.",
            },
            "pdf_not_found" => loc switch
            {
                "pl" => "Nie znaleziono pliku PDF w otwartym notatniku.",
                "de" => "PDF-Datei wurde im geöffneten Notizbuch nicht gefunden.",
                _ => "PDF file was not found in the open notebook.",
            },
            "pdf_invalid_path" => loc switch
            {
                "pl" => "Ścieżka pliku PDF jest nieprawidłowa lub wykracza poza katalog notatnika.",
                "de" => "Der PDF-Dateipfad ist ungültig oder liegt außerhalb des Notizbuchs.",
                _ => "PDF file path is invalid or escapes the notebook folder.",
            },
            "invalid_pdf" => loc switch
            {
                "pl" => "Plik nie jest prawidłowym dokumentem PDF (brak nagłówka %PDF-).",
                "de" => "Die Datei ist kein gültiges PDF-Dokument (%PDF--Header fehlt).",
                _ => "The file is not a valid PDF document (missing %PDF- header).",
            },
            "invalid_png_output" => loc switch
            {
                "pl" => "Renderer PDF nie zwrócił prawidłowego obrazu PNG.",
                "de" => "Der PDF-Renderer hat kein gültiges PNG-Bild zurückgegeben.",
                _ => "The PDF renderer did not return a valid PNG image.",
            },
            _ => string.IsNullOrWhiteSpace(rawMessage)
                ? loc switch
                {
                    "pl" => $"Nie udało się wyrenderować strony PDF ({errorCode}).",
                    "de" => $"PDF-Seite konnte nicht gerendert werden ({errorCode}).",
                    _ => $"Could not render PDF page ({errorCode}).",
                }
                : $"{rawMessage} ({errorCode})",
        };
    }

    private static bool IsValidPngBase64(string base64, out int byteLength)
    {
        byteLength = 0;
        if (string.IsNullOrWhiteSpace(base64))
        {
            return false;
        }
        try
        {
            byte[] bytes = Convert.FromBase64String(base64);
            byteLength = bytes.Length;
            // PNG signature: 89 50 4E 47 0D 0A 1A 0A
            return bytes.Length >= 8
                && bytes[0] == 0x89
                && bytes[1] == 0x50
                && bytes[2] == 0x4E
                && bytes[3] == 0x47
                && bytes[4] == 0x0D
                && bytes[5] == 0x0A
                && bytes[6] == 0x1A
                && bytes[7] == 0x0A;
        }
        catch (FormatException)
        {
            return false;
        }
    }

    public static BrulionWebViewerStatusModel DecodeWebViewerStatus(string url, BrulionRpcResponse resp)
    {
        if (resp.IsOk)
        {
            return new BrulionWebViewerStatusModel(url, true, string.Empty, "External HTTPS request permitted by host policy.");
        }
        string code = resp.ExtractErrorCode() ?? "host_tls_required";
        string msg = resp.ExtractErrorMessage() ?? "Remote web previews require an attached audited Rust TLS host runtime.";
        return new BrulionWebViewerStatusModel(url, false, code, msg);
    }

    public static List<BrulionBackupItemModel> DecodeBackups(string? json)
    {
        var list = new List<BrulionBackupItemModel>();
        if (!TryParseUnwrapped(json, out JsonDocument? doc, out JsonElement root))
        {
            return list;
        }
        using (doc)
        {
            if (!TryGetArray(root, out JsonElement arr, "backups", "items"))
            {
                return list;
            }
            foreach (JsonElement el in arr.EnumerateArray())
            {
                if (el.ValueKind != JsonValueKind.Object) continue;
                string id = GetString(el, "id", "backupId", "backup_id");
                if (string.IsNullOrWhiteSpace(id)) continue;
                string created = GetString(el, "created_at", "createdAt");
                ulong notes = GetUInt64(el, "note_count", "noteCount");
                ulong bytes = GetUInt64(el, "total_bytes", "totalBytes", "size_bytes", "sizeBytes");
                string checksum = GetString(el, "manifest_checksum", "manifestChecksum");
                string shortHash = checksum.Length > 8 ? checksum[..8] : checksum;
                string filePath = GetString(el, "file_path", "filePath");
                list.Add(new BrulionBackupItemModel(id, created, notes, bytes, shortHash, filePath));
            }
        }
        return list;
    }

    public static List<BrulionDiagLogModel> DecodeDiagLogs(string? json)
    {
        var list = new List<BrulionDiagLogModel>();
        if (!TryParseUnwrapped(json, out JsonDocument? doc, out JsonElement root))
        {
            return list;
        }
        using (doc)
        {
            if (!TryGetArray(root, out JsonElement arr, "logs", "entries", "items"))
            {
                return list;
            }
            foreach (JsonElement el in arr.EnumerateArray())
            {
                if (el.ValueKind != JsonValueKind.Object) continue;
                list.Add(new BrulionDiagLogModel(
                    GetUInt64(el, "seq"),
                    GetString(el, "level"),
                    GetString(el, "source"),
                    GetString(el, "message")));
            }
        }
        return list;
    }

    public static BrulionEngineStatusModel DecodeEngineStatus(string? engineJson, string? bootstrapJson)
    {
        bool available = false;
        string engine = "pure-blood";
        ulong rpcCount = 0;
        ulong hostCount = 0;
        string cryptoTcb = "delegate_rust_ffi";
        bool vaultOpen = false;
        string vaultRoot = string.Empty;
        ulong pageCount = 0;
        string language = "en";
        string theme = "nocny2";
        List<string> recents = [];

        if (TryParseUnwrapped(engineJson, out JsonDocument? eDoc, out JsonElement eRoot) && eRoot.ValueKind == JsonValueKind.Object)
        {
            using (eDoc)
            {
                available = GetBool(eRoot, "available");
                string eng = GetString(eRoot, "engine");
                if (!string.IsNullOrWhiteSpace(eng)) engine = eng;
                rpcCount = GetUInt64(eRoot, "rpcCount", "rpc_count");
                hostCount = GetUInt64(eRoot, "hostCommandCount", "host_command_count");
                string tcb = GetString(eRoot, "cryptoTcb", "crypto_tcb");
                if (!string.IsNullOrWhiteSpace(tcb)) cryptoTcb = tcb;
            }
        }
        if (TryParseUnwrapped(bootstrapJson, out JsonDocument? bDoc, out JsonElement bRoot) && bRoot.ValueKind == JsonValueKind.Object)
        {
            using (bDoc)
            {
                vaultOpen = GetBool(bRoot, "open");
                vaultRoot = GetString(bRoot, "vault_root", "vaultRoot");
                pageCount = GetUInt64(bRoot, "page_count", "pageCount");
                string lang = GetString(bRoot, "language");
                if (!string.IsNullOrWhiteSpace(lang)) language = lang;
                string th = GetString(bRoot, "theme");
                if (!string.IsNullOrWhiteSpace(th)) theme = th;
                recents = GetStringList(bRoot, "recent_vaults", "recentVaults");
            }
        }
        return new BrulionEngineStatusModel(available, engine, rpcCount, hostCount, cryptoTcb, vaultOpen, vaultRoot, pageCount, language, theme, recents);
    }

    public static List<BrulionSettingsEntryModel> DecodeSettingsEntries(string? json)
    {
        var list = new List<BrulionSettingsEntryModel>();
        if (!TryParseUnwrapped(json, out JsonDocument? doc, out JsonElement root))
        {
            return list;
        }
        using (doc)
        {
            if (root.ValueKind != JsonValueKind.Object && root.ValueKind != JsonValueKind.Array)
            {
                return list;
            }
            FlattenElement(root, string.Empty, list, maxEntries: 36, depth: 0);
        }
        return list;
    }

    public static List<BrulionEventEntryModel> DecodeEvents(string? json)
    {
        var list = new List<BrulionEventEntryModel>();
        if (!TryParseUnwrapped(json, out JsonDocument? doc, out JsonElement root))
        {
            return list;
        }
        using (doc)
        {
            if (root.ValueKind != JsonValueKind.Array)
            {
                return list;
            }
            foreach (JsonElement el in root.EnumerateArray())
            {
                if (el.ValueKind != JsonValueKind.Object) continue;
                string kind = GetString(el, "event", "kind", "type", "name");
                if (string.IsNullOrWhiteSpace(kind)) kind = "event";
                string detail = string.Empty;
                if (TryGetPropertyIgnoreCase(el, out JsonElement pEl, "payload", "data") && pEl.ValueKind == JsonValueKind.Object)
                {
                    detail = FormatCompactSummary(pEl);
                }
                else
                {
                    detail = FormatCompactSummary(el, skipKey: "event");
                }
                list.Add(new BrulionEventEntryModel(kind, detail));
            }
        }
        return list;
    }

    public static string FormatByteSize(ulong bytes)
    {
        if (bytes < 1024UL) return $"{bytes} B";
        if (bytes < 1024UL * 1024UL) return $"{bytes / 1024.0:0.#} KB";
        return $"{bytes / (1024.0 * 1024.0):0.##} MB";
    }

    public static string SanitizeId(string? value)
    {
        if (string.IsNullOrWhiteSpace(value)) return "item";
        var chars = new char[value.Length];
        for (int i = 0; i < value.Length; i++)
        {
            char c = value[i];
            chars[i] = char.IsLetterOrDigit(c) || c == '-' || c == '_' ? c : '_';
        }
        return new string(chars);
    }

    private static void FlattenElement(JsonElement el, string prefix, List<BrulionSettingsEntryModel> list, int maxEntries, int depth)
    {
        if (list.Count >= maxEntries || depth > 2)
        {
            return;
        }
        switch (el.ValueKind)
        {
            case JsonValueKind.Object:
                foreach (JsonProperty prop in el.EnumerateObject())
                {
                    if (list.Count >= maxEntries) break;
                    if (string.Equals(prop.Name, "ok", StringComparison.OrdinalIgnoreCase)
                        || string.Equals(prop.Name, "result_json", StringComparison.OrdinalIgnoreCase))
                    {
                        continue;
                    }
                    string label = HumanizeKey(prop.Name);
                    string fullKey = string.IsNullOrEmpty(prefix) ? label : $"{prefix} · {label}";
                    if (prop.Value.ValueKind == JsonValueKind.Object && depth < 1)
                    {
                        FlattenElement(prop.Value, fullKey, list, maxEntries, depth + 1);
                    }
                    else
                    {
                        list.Add(new BrulionSettingsEntryModel(fullKey, FormatScalarOrSummary(prop.Value)));
                    }
                }
                break;
            case JsonValueKind.Array:
                int count = el.GetArrayLength();
                if (count == 0)
                {
                    list.Add(new BrulionSettingsEntryModel(string.IsNullOrEmpty(prefix) ? "Items" : prefix, "0"));
                    return;
                }
                int shown = 0;
                foreach (JsonElement item in el.EnumerateArray())
                {
                    if (list.Count >= maxEntries || shown >= 10) break;
                    if (item.ValueKind == JsonValueKind.String)
                    {
                        list.Add(new BrulionSettingsEntryModel(string.IsNullOrEmpty(prefix) ? "Item" : prefix, item.GetString() ?? string.Empty));
                    }
                    else if (item.ValueKind == JsonValueKind.Object)
                    {
                        string title = GetString(item, "name", "title", "id", "action", "path", "format");
                        string value = GetString(item, "keys", "shortcut", "description", "status", "mime_type");
                        if (!string.IsNullOrWhiteSpace(title))
                        {
                            list.Add(new BrulionSettingsEntryModel(title, value));
                        }
                        else
                        {
                            list.Add(new BrulionSettingsEntryModel($"#{shown + 1}", FormatCompactSummary(item)));
                        }
                    }
                    shown++;
                }
                if (count > shown)
                {
                    list.Add(new BrulionSettingsEntryModel("Total", $"{count} items"));
                }
                break;
            default:
                list.Add(new BrulionSettingsEntryModel(string.IsNullOrEmpty(prefix) ? "Value" : prefix, FormatScalarOrSummary(el)));
                break;
        }
    }

    private static string FormatScalarOrSummary(JsonElement el) => el.ValueKind switch
    {
        JsonValueKind.String => el.GetString() ?? string.Empty,
        JsonValueKind.True => "Yes",
        JsonValueKind.False => "No",
        JsonValueKind.Number => el.GetRawText(),
        JsonValueKind.Null => "—",
        JsonValueKind.Array => el.GetArrayLength() == 0
            ? "None"
            : $"{el.GetArrayLength()} items",
        JsonValueKind.Object => FormatCompactSummary(el),
        _ => string.Empty,
    };

    private static string FormatCompactSummary(JsonElement obj, string? skipKey = null)
    {
        if (obj.ValueKind != JsonValueKind.Object) return string.Empty;
        var parts = new List<string>(3);
        foreach (JsonProperty p in obj.EnumerateObject())
        {
            if (skipKey is not null && string.Equals(p.Name, skipKey, StringComparison.OrdinalIgnoreCase)) continue;
            if (p.Value.ValueKind == JsonValueKind.Object || p.Value.ValueKind == JsonValueKind.Array) continue;
            string v = p.Value.ValueKind == JsonValueKind.String
                ? p.Value.GetString() ?? string.Empty
                : p.Value.ValueKind == JsonValueKind.True ? "yes"
                : p.Value.ValueKind == JsonValueKind.False ? "no"
                : p.Value.GetRawText();
            if (!string.IsNullOrWhiteSpace(v))
            {
                parts.Add($"{HumanizeKey(p.Name)}={v}");
            }
            if (parts.Count >= 3) break;
        }
        return string.Join(", ", parts);
    }

    private static string HumanizeKey(string key)
    {
        if (string.IsNullOrWhiteSpace(key)) return string.Empty;
        var chars = new List<char>(key.Length + 4);
        for (int i = 0; i < key.Length; i++)
        {
            char c = key[i];
            if (c == '_' || c == '-')
            {
                chars.Add(' ');
                continue;
            }
            if (i > 0 && char.IsUpper(c) && char.IsLower(key[i - 1]))
            {
                chars.Add(' ');
            }
            chars.Add(i == 0 ? char.ToUpperInvariant(c) : char.ToLowerInvariant(c));
        }
        return new string(chars.ToArray()).Trim();
    }

    private static bool TryGetArray(JsonElement root, out JsonElement array, params string[] keys)
    {
        if (root.ValueKind == JsonValueKind.Array)
        {
            array = root;
            return true;
        }
        if (root.ValueKind == JsonValueKind.Object)
        {
            foreach (string key in keys)
            {
                if (TryGetPropertyIgnoreCase(root, out JsonElement found, key) && found.ValueKind == JsonValueKind.Array)
                {
                    array = found;
                    return true;
                }
            }
        }
        array = default;
        return false;
    }

    private static bool TryGetPropertyIgnoreCase(JsonElement obj, out JsonElement value, params string[] names)
    {
        if (obj.ValueKind == JsonValueKind.Object)
        {
            foreach (string name in names)
            {
                if (obj.TryGetProperty(name, out value))
                {
                    return true;
                }
            }
            foreach (JsonProperty prop in obj.EnumerateObject())
            {
                foreach (string name in names)
                {
                    if (string.Equals(prop.Name, name, StringComparison.OrdinalIgnoreCase))
                    {
                        value = prop.Value;
                        return true;
                    }
                }
            }
        }
        value = default;
        return false;
    }

    private static bool TryGetStringProperty(JsonElement obj, out string? result, params string[] names)
    {
        if (TryGetPropertyIgnoreCase(obj, out JsonElement val, names) && val.ValueKind == JsonValueKind.String)
        {
            result = val.GetString();
            return true;
        }
        result = null;
        return false;
    }

    private static string GetString(JsonElement obj, params string[] names)
    {
        if (TryGetPropertyIgnoreCase(obj, out JsonElement val, names))
        {
            if (val.ValueKind == JsonValueKind.String)
            {
                return val.GetString() ?? string.Empty;
            }
            if (val.ValueKind == JsonValueKind.Number)
            {
                return val.GetRawText();
            }
        }
        return string.Empty;
    }

    private static string GetEnumOrString(JsonElement obj, params string[] names)
    {
        if (!TryGetPropertyIgnoreCase(obj, out JsonElement val, names))
        {
            return string.Empty;
        }
        if (val.ValueKind == JsonValueKind.String)
        {
            return val.GetString() ?? string.Empty;
        }
        if (val.ValueKind == JsonValueKind.Object)
        {
            foreach (JsonProperty prop in val.EnumerateObject())
            {
                return prop.Name;
            }
        }
        return string.Empty;
    }

    private static bool GetBool(JsonElement obj, params string[] names) =>
        TryGetPropertyIgnoreCase(obj, out JsonElement val, names) && val.ValueKind == JsonValueKind.True;

    private static ulong GetUInt64(JsonElement obj, params string[] names)
    {
        if (TryGetPropertyIgnoreCase(obj, out JsonElement val, names) && val.ValueKind == JsonValueKind.Number)
        {
            if (val.TryGetUInt64(out ulong u)) return u;
            if (val.TryGetInt64(out long i) && i >= 0) return (ulong)i;
            if (val.TryGetDouble(out double d) && d >= 0) return (ulong)d;
        }
        return 0;
    }

    private static double GetDouble(JsonElement obj, params string[] names) =>
        GetNullableDouble(obj, names) ?? 0.0;

    private static double? GetNullableDouble(JsonElement obj, params string[] names)
    {
        if (TryGetPropertyIgnoreCase(obj, out JsonElement val, names) && val.ValueKind == JsonValueKind.Number)
        {
            if (val.TryGetDouble(out double d)) return d;
        }
        return null;
    }

    private static List<string> GetStringList(JsonElement obj, params string[] names)
    {
        var list = new List<string>();
        if (TryGetPropertyIgnoreCase(obj, out JsonElement arr, names) && arr.ValueKind == JsonValueKind.Array)
        {
            foreach (JsonElement item in arr.EnumerateArray())
            {
                if (item.ValueKind == JsonValueKind.String)
                {
                    string s = item.GetString() ?? string.Empty;
                    if (!string.IsNullOrEmpty(s))
                    {
                        list.Add(s);
                    }
                }
            }
        }
        return list;
    }

    private static string FormatDateProperty(JsonElement obj, params string[] names)
    {
        if (!TryGetPropertyIgnoreCase(obj, out JsonElement val, names))
        {
            return string.Empty;
        }
        if (val.ValueKind == JsonValueKind.String)
        {
            return val.GetString() ?? string.Empty;
        }
        if (val.ValueKind == JsonValueKind.Object)
        {
            if (TryGetPropertyIgnoreCase(val, out JsonElement dateObj, "date") && dateObj.ValueKind == JsonValueKind.Object)
            {
                return FormatDateStruct(dateObj);
            }
            return FormatDateStruct(val);
        }
        return string.Empty;
    }

    private static string FormatDateStruct(JsonElement dateObj)
    {
        ulong y = GetUInt64(dateObj, "year");
        ulong m = GetUInt64(dateObj, "month");
        ulong d = GetUInt64(dateObj, "day");
        if (y > 0 && m > 0 && d > 0)
        {
            return string.Create(CultureInfo.InvariantCulture, $"{y:0000}-{m:00}-{d:00}");
        }
        return string.Empty;
    }

    private static string NormalizeSlashPath(string? raw)
    {
        if (string.IsNullOrWhiteSpace(raw)) return string.Empty;
        return raw.Trim().Replace('\\', '/').Trim('/');
    }

    private static void AddParentFolders(string folderPath, HashSet<string> set)
    {
        string[] parts = folderPath.Split('/', StringSplitOptions.RemoveEmptyEntries);
        string current = string.Empty;
        foreach (string part in parts)
        {
            current = string.IsNullOrEmpty(current) ? part : $"{current}/{part}";
            set.Add(current);
        }
    }

    private static string BaseName(string path)
    {
        string norm = NormalizeSlashPath(path);
        int idx = norm.LastIndexOf('/');
        return idx >= 0 ? norm[(idx + 1)..] : norm;
    }

    private static string ParentFolder(string path)
    {
        string norm = NormalizeSlashPath(path);
        int idx = norm.LastIndexOf('/');
        return idx > 0 ? norm[..idx] : string.Empty;
    }
}
