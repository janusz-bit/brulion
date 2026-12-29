using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Text;
using System.Text.Json;

namespace Brulion.WinUI;

/// <summary>
/// Clamped pan/zoom viewport state shared by the interactive Canvas and Graph surfaces.
/// All coordinates and zoom factors remain strictly finite.
/// </summary>
public sealed class BrulionViewportState
{
    public const double MinZoom = 0.25;
    public const double MaxZoom = 4.0;
    public const double DefaultZoom = 1.0;
    public const double ZoomStep = 0.25;

    public double PanX { get; private set; }
    public double PanY { get; private set; }
    public double Zoom { get; private set; } = DefaultZoom;

    public string ZoomLabel => $"{(int)Math.Round(Zoom * 100.0)}%";
    public string PanLabel => $"({PanX:0}, {PanY:0})";

    public void PanBy(double dx, double dy)
    {
        if (double.IsFinite(dx))
        {
            PanX = Math.Clamp(PanX + dx, -100_000.0, 100_000.0);
        }
        if (double.IsFinite(dy))
        {
            PanY = Math.Clamp(PanY + dy, -100_000.0, 100_000.0);
        }
    }

    public void SetZoom(double zoom)
    {
        if (!double.IsFinite(zoom))
        {
            return;
        }
        Zoom = Math.Clamp(zoom, MinZoom, MaxZoom);
    }

    public void ZoomBy(double delta)
    {
        if (!double.IsFinite(delta))
        {
            return;
        }
        SetZoom(Zoom + delta);
    }

    public void Reset()
    {
        PanX = 0.0;
        PanY = 0.0;
        Zoom = DefaultZoom;
    }

    public (double X, double Y) WorldToScreen(double worldX, double worldY) =>
        (worldX * Zoom + PanX, worldY * Zoom + PanY);

    public (double X, double Y) ScreenToWorld(double screenX, double screenY) =>
        ((screenX - PanX) / Zoom, (screenY - PanY) / Zoom);
}

/// <summary>Deterministic 2D layout node for the interactive knowledge Graph surface.</summary>
public sealed record BrulionGraphLayoutNode(
    string Id,
    string Title,
    ulong Degree,
    double X,
    double Y)
{
    public string DisplayTitle => string.IsNullOrWhiteSpace(Title) ? Id : Title;
    public string DegreeLabel => $"{Degree} links";
}

/// <summary>Canvas 1.0 serialization, URL safety, and hit-testing helpers matching <c>brulion_canvas</c>.</summary>
public static class BrulionCanvasHelpers
{
    public static bool IsSafeCanvasUrl(string? url)
    {
        if (string.IsNullOrWhiteSpace(url))
        {
            return false;
        }
        string trimmed = url.Trim();
        if (trimmed.Length > 8192)
        {
            return false;
        }
        foreach (char ch in url)
        {
            if (char.IsControl(ch))
            {
                return false;
            }
        }

        int colonIdx = -1;
        for (int i = 0; i < trimmed.Length; i++)
        {
            char ch = trimmed[i];
            if (ch == ':')
            {
                colonIdx = i;
                break;
            }
            if (ch == '/' || ch == '?' || ch == '#')
            {
                break;
            }
        }

        if (colonIdx < 0)
        {
            return true;
        }
        if (colonIdx == 0)
        {
            return false;
        }

        string scheme = trimmed[..colonIdx].Replace(" ", string.Empty, StringComparison.Ordinal).ToLowerInvariant();
        return scheme is "http" or "https" or "mailto";
    }

    public static string SerializeCanvasJson(BrulionCanvasDocModel doc)
    {
        ArgumentNullException.ThrowIfNull(doc);
        var nodeIds = new HashSet<string>(StringComparer.Ordinal);
        var sb = new StringBuilder(256 + doc.Nodes.Count * 128 + doc.Edges.Count * 96);
        sb.Append("{\"nodes\":[");
        for (int i = 0; i < doc.Nodes.Count; i++)
        {
            BrulionCanvasNodeModel n = doc.Nodes[i];
            if (string.IsNullOrWhiteSpace(n.Id))
            {
                throw new ArgumentException("Canvas node id must be non-empty.", nameof(doc));
            }
            if (!nodeIds.Add(n.Id))
            {
                throw new ArgumentException($"Duplicate canvas node id '{n.Id}'.", nameof(doc));
            }
            if (!double.IsFinite(n.X) || !double.IsFinite(n.Y) || !double.IsFinite(n.Width) || !double.IsFinite(n.Height))
            {
                throw new ArgumentException($"Canvas node '{n.Id}' has non-finite geometry.", nameof(doc));
            }
            double w = n.Width > 0.0 ? n.Width : 200.0;
            double h = n.Height > 0.0 ? n.Height : 96.0;
            string kind = NormalizeNodeKind(n.Kind);

            if (i > 0) sb.Append(',');
            sb.Append("{\"id\":\"");
            sb.Append(BrulionViewModel.EscapeJson(n.Id));
            sb.Append("\",\"type\":\"");
            sb.Append(kind);
            sb.Append("\",\"x\":");
            sb.Append(n.X.ToString(CultureInfo.InvariantCulture));
            sb.Append(",\"y\":");
            sb.Append(n.Y.ToString(CultureInfo.InvariantCulture));
            sb.Append(",\"width\":");
            sb.Append(w.ToString(CultureInfo.InvariantCulture));
            sb.Append(",\"height\":");
            sb.Append(h.ToString(CultureInfo.InvariantCulture));

            switch (kind)
            {
                case "file":
                    string filePath = !string.IsNullOrWhiteSpace(n.File) ? n.File : n.Label;
                    sb.Append(",\"file\":\"");
                    sb.Append(BrulionViewModel.EscapeJson(BrulionViewModel.NormalizeNotePath(filePath)));
                    sb.Append('"');
                    break;
                case "link":
                    if (!IsSafeCanvasUrl(n.Label))
                    {
                        throw new ArgumentException($"Canvas link node '{n.Id}' has disallowed URL.", nameof(doc));
                    }
                    sb.Append(",\"url\":\"");
                    sb.Append(BrulionViewModel.EscapeJson(n.Label.Trim()));
                    sb.Append('"');
                    break;
                case "group":
                    if (!string.IsNullOrWhiteSpace(n.Label))
                    {
                        sb.Append(",\"label\":\"");
                        sb.Append(BrulionViewModel.EscapeJson(n.Label));
                        sb.Append('"');
                    }
                    break;
                default:
                    sb.Append(",\"text\":\"");
                    sb.Append(BrulionViewModel.EscapeJson(n.Label));
                    sb.Append('"');
                    break;
            }
            sb.Append('}');
        }

        sb.Append("],\"edges\":[");
        int emittedEdges = 0;
        for (int i = 0; i < doc.Edges.Count; i++)
        {
            BrulionCanvasEdgeModel e = doc.Edges[i];
            if (!nodeIds.Contains(e.FromNode) || !nodeIds.Contains(e.ToNode))
            {
                continue;
            }
            if (emittedEdges > 0) sb.Append(',');
            emittedEdges++;
            sb.Append("{\"id\":\"");
            sb.Append(BrulionViewModel.EscapeJson(string.IsNullOrWhiteSpace(e.Id) ? $"edge-{emittedEdges}" : e.Id));
            sb.Append("\",\"fromNode\":\"");
            sb.Append(BrulionViewModel.EscapeJson(e.FromNode));
            sb.Append("\",\"toNode\":\"");
            sb.Append(BrulionViewModel.EscapeJson(e.ToNode));
            sb.Append('"');
            if (!string.IsNullOrWhiteSpace(e.Label))
            {
                sb.Append(",\"label\":\"");
                sb.Append(BrulionViewModel.EscapeJson(e.Label));
                sb.Append('"');
            }
            sb.Append('}');
        }
        sb.Append("]}");
        return sb.ToString();
    }

    public static string NormalizeNodeKind(string? raw) => (raw ?? string.Empty).Trim().ToLowerInvariant() switch
    {
        "file" => "file",
        "link" => "link",
        "group" => "group",
        _ => "text",
    };

    public static BrulionCanvasNodeModel? HitTestNode(
        BrulionCanvasDocModel? doc,
        BrulionViewportState viewport,
        double screenX,
        double screenY)
    {
        if (doc is null || doc.Nodes.Count == 0 || !double.IsFinite(screenX) || !double.IsFinite(screenY))
        {
            return null;
        }
        (double wx, double wy) = viewport.ScreenToWorld(screenX, screenY);
        for (int i = doc.Nodes.Count - 1; i >= 0; i--)
        {
            BrulionCanvasNodeModel n = doc.Nodes[i];
            double w = n.Width > 0.0 ? n.Width : 200.0;
            double h = n.Height > 0.0 ? n.Height : 96.0;
            if (wx >= n.X && wx <= n.X + w && wy >= n.Y && wy <= n.Y + h)
            {
                return n;
            }
        }
        return null;
    }

    public static List<BrulionGraphLayoutNode> ComputeGraphLayout(
        BrulionGraphDataModel? graph,
        double centerX = 280.0,
        double centerY = 180.0,
        double radius = 140.0)
    {
        var result = new List<BrulionGraphLayoutNode>();
        if (graph is null || graph.Nodes.Count == 0)
        {
            return result;
        }
        if (graph.Nodes.Count == 1)
        {
            BrulionGraphNodeModel only = graph.Nodes[0];
            result.Add(new BrulionGraphLayoutNode(only.Id, only.Title, only.Degree, centerX, centerY));
            return result;
        }

        double step = 2.0 * Math.PI / graph.Nodes.Count;
        double scaledRadius = Math.Max(radius, graph.Nodes.Count * 22.0);
        for (int i = 0; i < graph.Nodes.Count; i++)
        {
            BrulionGraphNodeModel node = graph.Nodes[i];
            double angle = -Math.PI / 2.0 + i * step;
            double x = centerX + Math.Cos(angle) * scaledRadius;
            double y = centerY + Math.Sin(angle) * scaledRadius;
            result.Add(new BrulionGraphLayoutNode(node.Id, node.Title, node.Degree, x, y));
        }
        return result;
    }

    public static BrulionGraphLayoutNode? HitTestGraphNode(
        IReadOnlyList<BrulionGraphLayoutNode> nodes,
        BrulionViewportState viewport,
        double screenX,
        double screenY,
        double hitRadiusScreen = 32.0)
    {
        if (nodes.Count == 0 || !double.IsFinite(screenX) || !double.IsFinite(screenY))
        {
            return null;
        }
        double r2 = hitRadiusScreen * hitRadiusScreen;
        BrulionGraphLayoutNode? best = null;
        double bestDist2 = r2;
        for (int i = 0; i < nodes.Count; i++)
        {
            BrulionGraphLayoutNode node = nodes[i];
            (double sx, double sy) = viewport.WorldToScreen(node.X, node.Y);
            double dx = screenX - sx;
            double dy = screenY - sy;
            double dist2 = dx * dx + dy * dy;
            if (dist2 <= bestDist2)
            {
                bestDist2 = dist2;
                best = node;
            }
        }
        return best;
    }
}

// =============================================================================
// Declarative Extension ViewTree Model & Safe Bounded Decoder
// =============================================================================

public enum BrulionViewTreeNodeKind
{
    Column = 0,
    Row = 1,
    Card = 2,
    Grid = 3,
    Heading = 4,
    Text = 5,
    Button = 6,
    Input = 7,
    Toggle = 8,
    List = 9,
    Badge = 10,
    Divider = 11,
    Link = 12,
    Open = 13,
    Check = 14,
    Stats = 15,
    Empty = 16,
    Progress = 17,
    Markdown = 18,
    Unknown = 19,
}

public sealed record BrulionViewTreeNode(
    string Id,
    BrulionViewTreeNodeKind Kind,
    string Text,
    string Title,
    string Value,
    string Placeholder,
    string Tone,
    bool Checked,
    double NumericValue,
    double NumericMax,
    string ActionId,
    string Target,
    string ArgsJson,
    string ExtId,
    int Depth,
    IReadOnlyList<BrulionViewTreeNode> Children)
{
    public double IndentPixels => Math.Min(Depth, 8) * 14.0;
    public bool IsButton => Kind is BrulionViewTreeNodeKind.Button or BrulionViewTreeNodeKind.Open;
    public bool IsLink => Kind == BrulionViewTreeNodeKind.Link;
    public bool IsToggle => Kind is BrulionViewTreeNodeKind.Toggle or BrulionViewTreeNodeKind.Check;
    public bool IsInput => Kind == BrulionViewTreeNodeKind.Input;
    public bool IsDivider => Kind == BrulionViewTreeNodeKind.Divider;
    public bool IsBadge => Kind == BrulionViewTreeNodeKind.Badge;
    public bool IsHeading => Kind == BrulionViewTreeNodeKind.Heading;
    public bool IsInteractive => IsButton || IsLink || IsToggle || IsInput;

    public string DisplayLabel => Kind switch
    {
        BrulionViewTreeNodeKind.Divider => "────────────────",
        BrulionViewTreeNodeKind.Badge => string.IsNullOrWhiteSpace(Value) ? Text : $"{Text}: {Value}",
        BrulionViewTreeNodeKind.Progress => $"{(string.IsNullOrWhiteSpace(Title) ? Text : Title)} ({NumericValue:0.#}/{NumericMax:0.#})",
        BrulionViewTreeNodeKind.Heading => !string.IsNullOrWhiteSpace(Text) ? Text : Title,
        BrulionViewTreeNodeKind.Empty => string.IsNullOrWhiteSpace(Title) ? Text : $"{Title} — {Text}",
        BrulionViewTreeNodeKind.Card => !string.IsNullOrWhiteSpace(Title) ? Title : Text,
        BrulionViewTreeNodeKind.Button or BrulionViewTreeNodeKind.Open or BrulionViewTreeNodeKind.Link =>
            !string.IsNullOrWhiteSpace(Text) ? Text : (!string.IsNullOrWhiteSpace(Title) ? Title : Target),
        BrulionViewTreeNodeKind.Toggle or BrulionViewTreeNodeKind.Check =>
            !string.IsNullOrWhiteSpace(Text) ? Text : Title,
        BrulionViewTreeNodeKind.Input =>
            !string.IsNullOrWhiteSpace(Title) ? Title : (!string.IsNullOrWhiteSpace(Text) ? Text : Placeholder),
        _ => !string.IsNullOrWhiteSpace(Text) ? Text : (!string.IsNullOrWhiteSpace(Title) ? Title : Value),
    };

    public string KindBadge => Kind.ToString().ToLowerInvariant();
    public string AutomationId => $"extension.node.{BrulionJsonDecoders.SanitizeId(Id)}";
}

public sealed record BrulionViewTreeDecodeResult(
    bool IsOk,
    string ExtId,
    string ViewId,
    string Title,
    BrulionViewTreeNode? Root,
    IReadOnlyList<BrulionViewTreeNode> FlatNodes,
    string ErrorCode,
    string ErrorMessage);

public static class BrulionViewTreeDecoder
{
    public const int MaxDepth = 16;
    public const int MaxNodes = 512;
    public const int MaxChildrenPerNode = 128;

    private static readonly JsonDocumentOptions SafeReaderOptions = new()
    {
        MaxDepth = 64,
        AllowTrailingCommas = false,
        CommentHandling = JsonCommentHandling.Disallow,
    };

    public static BrulionViewTreeDecodeResult Decode(string? json, string defaultExtId = "", string defaultViewId = "")
    {
        if (string.IsNullOrWhiteSpace(json))
        {
            return Fail("view_tree_empty", "Extension view payload is empty.", defaultExtId, defaultViewId);
        }

        JsonDocument? doc = null;
        try
        {
            doc = JsonDocument.Parse(json, SafeReaderOptions);
            JsonElement root = UnwrapEnvelope(ref doc);
            if (root.ValueKind != JsonValueKind.Object)
            {
                return Fail("view_tree_invalid_root", "Extension view payload must be a JSON object.", defaultExtId, defaultViewId);
            }

            // Detect Blood ExtensionViewResult shape: { ext_id, view_id, title, stats, rows }
            if (!root.TryGetProperty("type", out _)
                && (root.TryGetProperty("stats", out _) || root.TryGetProperty("rows", out _)))
            {
                return DecodeBloodExtensionViewResult(root, defaultExtId, defaultViewId);
            }

            // Detect wrapped { view: {...} } or { tree: {...} }
            JsonElement treeRoot = root;
            string extId = GetStr(root, "ext_id", "extId");
            if (string.IsNullOrWhiteSpace(extId)) extId = defaultExtId;
            string viewId = GetStr(root, "view_id", "viewId");
            if (string.IsNullOrWhiteSpace(viewId)) viewId = defaultViewId;
            string docTitle = GetStr(root, "title");

            if (!treeRoot.TryGetProperty("type", out _))
            {
                if (treeRoot.TryGetProperty("tree", out JsonElement t) && t.ValueKind == JsonValueKind.Object)
                {
                    treeRoot = t;
                }
                else if (treeRoot.TryGetProperty("view", out JsonElement v) && v.ValueKind == JsonValueKind.Object)
                {
                    treeRoot = v;
                }
            }

            int nodeCounter = 0;
            var flat = new List<BrulionViewTreeNode>();
            BrulionViewTreeNode parsed = ParseNode(treeRoot, extId, depth: 0, ref nodeCounter, flat);
            string resolvedTitle = !string.IsNullOrWhiteSpace(docTitle)
                ? docTitle
                : (parsed.IsHeading ? parsed.DisplayLabel : viewId);

            return new BrulionViewTreeDecodeResult(true, extId, viewId, resolvedTitle, parsed, flat, string.Empty, string.Empty);
        }
        catch (ViewTreeLimitException ex)
        {
            return Fail(ex.ErrorCode, ex.Message, defaultExtId, defaultViewId);
        }
        catch (JsonException ex)
        {
            return Fail("view_tree_malformed_json", $"Malformed extension ViewTree JSON: {ex.Message}", defaultExtId, defaultViewId);
        }
        finally
        {
            doc?.Dispose();
        }
    }

    private static BrulionViewTreeDecodeResult DecodeBloodExtensionViewResult(
        JsonElement root,
        string defaultExtId,
        string defaultViewId)
    {
        string extId = GetStr(root, "ext_id", "extId");
        if (string.IsNullOrWhiteSpace(extId)) extId = defaultExtId;
        string viewId = GetStr(root, "view_id", "viewId");
        if (string.IsNullOrWhiteSpace(viewId)) viewId = defaultViewId;
        string title = GetStr(root, "title");
        if (string.IsNullOrWhiteSpace(title)) title = viewId;

        int counter = 0;
        var flat = new List<BrulionViewTreeNode>();
        var children = new List<BrulionViewTreeNode>();

        var heading = new BrulionViewTreeNode(
            $"vt-{++counter}", BrulionViewTreeNodeKind.Heading, title, title, string.Empty,
            string.Empty, string.Empty, false, 0, 0, string.Empty, string.Empty, "{}", extId, 1, []);
        children.Add(heading);
        flat.Add(heading);

        if (root.TryGetProperty("stats", out JsonElement statsEl) && statsEl.ValueKind == JsonValueKind.Array)
        {
            var statChildren = new List<BrulionViewTreeNode>();
            foreach (JsonElement s in statsEl.EnumerateArray())
            {
                if (counter >= MaxNodes) break;
                if (s.ValueKind != JsonValueKind.Object) continue;
                string label = GetStr(s, "label");
                string value = GetStr(s, "value");
                var badge = new BrulionViewTreeNode(
                    $"vt-{++counter}", BrulionViewTreeNodeKind.Badge, label, label, value,
                    string.Empty, "accent", false, 0, 0, string.Empty, string.Empty, "{}", extId, 2, []);
                statChildren.Add(badge);
                flat.Add(badge);
            }
            if (statChildren.Count > 0)
            {
                var row = new BrulionViewTreeNode(
                    $"vt-{++counter}", BrulionViewTreeNodeKind.Row, string.Empty, "Stats", string.Empty,
                    string.Empty, string.Empty, false, 0, 0, string.Empty, string.Empty, "{}", extId, 1, statChildren);
                children.Add(row);
            }
        }

        if (root.TryGetProperty("rows", out JsonElement rowsEl) && rowsEl.ValueKind == JsonValueKind.Array)
        {
            var rowChildren = new List<BrulionViewTreeNode>();
            foreach (JsonElement r in rowsEl.EnumerateArray())
            {
                if (counter >= MaxNodes) break;
                string text = r.ValueKind == JsonValueKind.String ? r.GetString() ?? string.Empty : r.GetRawText();
                if (string.IsNullOrWhiteSpace(text)) continue;
                var item = new BrulionViewTreeNode(
                    $"vt-{++counter}", BrulionViewTreeNodeKind.Text, text, string.Empty, string.Empty,
                    string.Empty, string.Empty, false, 0, 0, string.Empty, string.Empty, "{}", extId, 2, []);
                rowChildren.Add(item);
                flat.Add(item);
            }
            if (rowChildren.Count > 0)
            {
                var listNode = new BrulionViewTreeNode(
                    $"vt-{++counter}", BrulionViewTreeNodeKind.List, string.Empty, "Items", string.Empty,
                    string.Empty, string.Empty, false, 0, 0, string.Empty, string.Empty, "{}", extId, 1, rowChildren);
                children.Add(listNode);
            }
        }

        if (children.Count == 1)
        {
            var empty = new BrulionViewTreeNode(
                $"vt-{++counter}", BrulionViewTreeNodeKind.Empty, "No items reported by this extension view.",
                title, string.Empty, string.Empty, string.Empty, false, 0, 0, string.Empty, string.Empty, "{}", extId, 1, []);
            children.Add(empty);
            flat.Add(empty);
        }

        var rootNode = new BrulionViewTreeNode(
            "vt-root", BrulionViewTreeNodeKind.Column, string.Empty, title, string.Empty,
            string.Empty, string.Empty, false, 0, 0, string.Empty, string.Empty, "{}", extId, 0, children);
        return new BrulionViewTreeDecodeResult(true, extId, viewId, title, rootNode, flat, string.Empty, string.Empty);
    }

    private static BrulionViewTreeNode ParseNode(
        JsonElement el,
        string extId,
        int depth,
        ref int counter,
        List<BrulionViewTreeNode> flat)
    {
        if (depth > MaxDepth)
        {
            throw new ViewTreeLimitException(
                "view_tree_max_depth_exceeded",
                $"Extension ViewTree exceeds maximum nesting depth ({MaxDepth}).");
        }
        if (el.ValueKind != JsonValueKind.Object)
        {
            throw new JsonException("ViewTree node must be a JSON object.");
        }
        if (counter >= MaxNodes)
        {
            throw new ViewTreeLimitException(
                "view_tree_max_nodes_exceeded",
                $"Extension ViewTree exceeds maximum node count ({MaxNodes}).");
        }

        counter++;
        string rawType = GetStr(el, "type", "kind");
        BrulionViewTreeNodeKind kind = ParseKind(rawType);
        string id = GetStr(el, "id");
        if (string.IsNullOrWhiteSpace(id)) id = $"vt-{counter}";
        string text = GetStr(el, "text", "label", "content");
        string title = GetStr(el, "title");
        string value = GetStr(el, "value");
        string placeholder = GetStr(el, "placeholder");
        string tone = GetStr(el, "tone");
        bool isChecked = GetBool(el, "checked", "value", "enabled");
        double numVal = GetDouble(el, "value");
        double numMax = GetDouble(el, "max");
        if (numMax <= 0.0) numMax = 1.0;
        string actionId = GetStr(el, "action", "command", "onClick", "actionId");
        string target = GetStr(el, "target", "href", "page", "view", "url");
        string argsJson = el.TryGetProperty("args", out JsonElement argsEl) && argsEl.ValueKind != JsonValueKind.Null
            ? argsEl.GetRawText()
            : "{}";

        // Enforce safe target validation on links at decode time so UI never displays clickable disallowed URIs.
        if (kind == BrulionViewTreeNodeKind.Link && !string.IsNullOrWhiteSpace(target) && !IsSafeExtensionLink(target))
        {
            throw new ViewTreeLimitException(
                "view_tree_unsafe_link",
                $"Extension ViewTree link target '{target}' is blocked by security policy.");
        }

        var children = new List<BrulionViewTreeNode>();
        bool emitSelf = kind is not (BrulionViewTreeNodeKind.Column or BrulionViewTreeNodeKind.Row or BrulionViewTreeNodeKind.Grid or BrulionViewTreeNodeKind.List)
            || !string.IsNullOrWhiteSpace(title)
            || !string.IsNullOrWhiteSpace(text);

        int selfSlot = -1;
        if (emitSelf)
        {
            selfSlot = flat.Count;
            flat.Add(null!);
        }

        if (el.TryGetProperty("children", out JsonElement kids) && kids.ValueKind == JsonValueKind.Array)
        {
            int count = 0;
            foreach (JsonElement childEl in kids.EnumerateArray())
            {
                if (++count > MaxChildrenPerNode)
                {
                    throw new ViewTreeLimitException(
                        "view_tree_max_children_exceeded",
                        $"Extension ViewTree node '{id}' exceeds maximum child count ({MaxChildrenPerNode}).");
                }
                children.Add(ParseNode(childEl, extId, depth + 1, ref counter, flat));
            }
        }
        else if (el.TryGetProperty("items", out JsonElement items) && items.ValueKind == JsonValueKind.Array)
        {
            int count = 0;
            foreach (JsonElement itemEl in items.EnumerateArray())
            {
                if (++count > MaxChildrenPerNode)
                {
                    throw new ViewTreeLimitException(
                        "view_tree_max_children_exceeded",
                        $"Extension ViewTree node '{id}' exceeds maximum item count ({MaxChildrenPerNode}).");
                }
                if (itemEl.ValueKind == JsonValueKind.Object)
                {
                    children.Add(ParseNode(itemEl, extId, depth + 1, ref counter, flat));
                }
                else if (itemEl.ValueKind == JsonValueKind.String)
                {
                    if (counter >= MaxNodes)
                    {
                        throw new ViewTreeLimitException(
                            "view_tree_max_nodes_exceeded",
                            $"Extension ViewTree exceeds maximum node count ({MaxNodes}).");
                    }
                    counter++;
                    var txtNode = new BrulionViewTreeNode(
                        $"vt-{counter}", BrulionViewTreeNodeKind.Text, itemEl.GetString() ?? string.Empty,
                        string.Empty, string.Empty, string.Empty, string.Empty, false, 0, 0,
                        string.Empty, string.Empty, "{}", extId, depth + 1, []);
                    children.Add(txtNode);
                    flat.Add(txtNode);
                }
            }
        }

        var node = new BrulionViewTreeNode(
            id, kind, text, title, value, placeholder, tone, isChecked,
            numVal, numMax, actionId, target, argsJson, extId, depth, children);
        if (selfSlot >= 0)
        {
            flat[selfSlot] = node;
        }
        return node;
    }

    public static bool IsSafeExtensionLink(string? target)
    {
        if (string.IsNullOrWhiteSpace(target))
        {
            return false;
        }
        string trimmed = target.Trim();
        foreach (char ch in trimmed)
        {
            if (char.IsControl(ch))
            {
                return false;
            }
        }
        if (trimmed.Contains(':', StringComparison.Ordinal))
        {
            return BrulionCanvasHelpers.IsSafeCanvasUrl(trimmed)
                && (trimmed.StartsWith("https://", StringComparison.OrdinalIgnoreCase)
                    || trimmed.StartsWith("http://", StringComparison.OrdinalIgnoreCase)
                    || trimmed.StartsWith("mailto:", StringComparison.OrdinalIgnoreCase));
        }
        try
        {
            _ = BrulionViewModel.NormalizeNotePath(trimmed);
            return true;
        }
        catch (ArgumentException)
        {
            return false;
        }
    }

    private static BrulionViewTreeNodeKind ParseKind(string? raw) => (raw ?? string.Empty).Trim().ToLowerInvariant() switch
    {
        "column" or "col" => BrulionViewTreeNodeKind.Column,
        "row" => BrulionViewTreeNodeKind.Row,
        "card" => BrulionViewTreeNodeKind.Card,
        "grid" => BrulionViewTreeNodeKind.Grid,
        "heading" => BrulionViewTreeNodeKind.Heading,
        "text" => BrulionViewTreeNodeKind.Text,
        "button" => BrulionViewTreeNodeKind.Button,
        "input" => BrulionViewTreeNodeKind.Input,
        "toggle" => BrulionViewTreeNodeKind.Toggle,
        "list" => BrulionViewTreeNodeKind.List,
        "badge" => BrulionViewTreeNodeKind.Badge,
        "divider" => BrulionViewTreeNodeKind.Divider,
        "link" => BrulionViewTreeNodeKind.Link,
        "open" => BrulionViewTreeNodeKind.Open,
        "check" => BrulionViewTreeNodeKind.Check,
        "stats" => BrulionViewTreeNodeKind.Stats,
        "empty" => BrulionViewTreeNodeKind.Empty,
        "progress" => BrulionViewTreeNodeKind.Progress,
        "markdown" => BrulionViewTreeNodeKind.Markdown,
        _ => BrulionViewTreeNodeKind.Unknown,
    };

    private static JsonElement UnwrapEnvelope(ref JsonDocument doc)
    {
        JsonElement cur = doc.RootElement;
        for (int i = 0; i < 4 && cur.ValueKind == JsonValueKind.Object; i++)
        {
            if (cur.TryGetProperty("result_json", out JsonElement rj) && rj.ValueKind == JsonValueKind.String)
            {
                string? nested = rj.GetString();
                if (!string.IsNullOrWhiteSpace(nested))
                {
                    JsonDocument nextDoc = JsonDocument.Parse(nested, SafeReaderOptions);
                    doc.Dispose();
                    doc = nextDoc;
                    cur = doc.RootElement;
                    continue;
                }
            }
            if (cur.TryGetProperty("result", out JsonElement res) && res.ValueKind == JsonValueKind.Object)
            {
                cur = res;
                continue;
            }
            break;
        }
        return cur;
    }

    private static string GetStr(JsonElement el, params string[] names)
    {
        foreach (string n in names)
        {
            if (el.TryGetProperty(n, out JsonElement p))
            {
                if (p.ValueKind == JsonValueKind.String) return p.GetString() ?? string.Empty;
                if (p.ValueKind == JsonValueKind.Number) return p.GetRawText();
            }
        }
        return string.Empty;
    }

    private static bool GetBool(JsonElement el, params string[] names)
    {
        foreach (string n in names)
        {
            if (el.TryGetProperty(n, out JsonElement p))
            {
                if (p.ValueKind == JsonValueKind.True) return true;
                if (p.ValueKind == JsonValueKind.False) return false;
            }
        }
        return false;
    }

    private static double GetDouble(JsonElement el, params string[] names)
    {
        foreach (string n in names)
        {
            if (el.TryGetProperty(n, out JsonElement p) && p.ValueKind == JsonValueKind.Number && p.TryGetDouble(out double d) && double.IsFinite(d))
            {
                return d;
            }
        }
        return 0.0;
    }

    private static BrulionViewTreeDecodeResult Fail(string code, string message, string extId, string viewId) =>
        new(false, extId, viewId, string.Empty, null, [], code, message);

    private sealed class ViewTreeLimitException : Exception
    {
        public string ErrorCode { get; }
        public ViewTreeLimitException(string errorCode, string message) : base(message)
        {
            ErrorCode = errorCode;
        }
    }
}

// =============================================================================
// Excalidraw-Compatible Vector DrawingBoard Model & Undo/Redo Document
// =============================================================================

public enum BrulionDrawingTool
{
    Select = 0,
    Pen = 1,
    Rect = 2,
    Ellipse = 3,
    Arrow = 4,
    Text = 5,
}

public enum BrulionDrawingElementKind
{
    Freedraw = 0,
    Rectangle = 1,
    Ellipse = 2,
    Diamond = 3,
    Line = 4,
    Arrow = 5,
    Text = 6,
}

public readonly record struct BrulionDrawingPoint(double X, double Y, double Pressure = 0.5);

public sealed record BrulionDrawingElement(
    string Id,
    BrulionDrawingElementKind Kind,
    double X,
    double Y,
    double Width,
    double Height,
    IReadOnlyList<BrulionDrawingPoint> Points,
    string StrokeColor,
    string BackgroundColor,
    double StrokeWidth,
    int Opacity = 100,
    string Text = "",
    double Angle = 0.0)
{
    public string KindWireName => Kind switch
    {
        BrulionDrawingElementKind.Freedraw => "freedraw",
        BrulionDrawingElementKind.Rectangle => "rectangle",
        BrulionDrawingElementKind.Ellipse => "ellipse",
        BrulionDrawingElementKind.Diamond => "diamond",
        BrulionDrawingElementKind.Line => "line",
        BrulionDrawingElementKind.Arrow => "arrow",
        BrulionDrawingElementKind.Text => "text",
        _ => "freedraw",
    };

    public bool HitTest(double px, double py, double tolerance = 8.0)
    {
        double minX = X - tolerance;
        double minY = Y - tolerance;
        double maxX = X + Math.Max(Width, 24.0) + tolerance;
        double maxY = Y + Math.Max(Height, 20.0) + tolerance;
        if (Kind is BrulionDrawingElementKind.Freedraw or BrulionDrawingElementKind.Line or BrulionDrawingElementKind.Arrow && Points.Count > 0)
        {
            double lMinX = double.PositiveInfinity, lMinY = double.PositiveInfinity;
            double lMaxX = double.NegativeInfinity, lMaxY = double.NegativeInfinity;
            foreach (BrulionDrawingPoint pt in Points)
            {
                double wx = X + pt.X;
                double wy = Y + pt.Y;
                if (wx < lMinX) lMinX = wx;
                if (wy < lMinY) lMinY = wy;
                if (wx > lMaxX) lMaxX = wx;
                if (wy > lMaxY) lMaxY = wy;
            }
            minX = lMinX - tolerance;
            minY = lMinY - tolerance;
            maxX = lMaxX + tolerance;
            maxY = lMaxY + tolerance;
        }
        return px >= minX && px <= maxX && py >= minY && py <= maxY;
    }
}

public static class BrulionDrawingPalette
{
    public static readonly IReadOnlyList<string> Nocny2Swatches =
    [
        BrulionThemeTokens.Nocny2Fg,
        BrulionThemeTokens.Nocny2Accent,
        "#66c2ff",
        "#7bd88f",
        "#ffd866",
        "#a9a9b1",
    ];

    public static readonly IReadOnlyList<string> Papier2Swatches =
    [
        BrulionThemeTokens.Papier2Fg,
        BrulionThemeTokens.Papier2Accent,
        "#0b5cad",
        "#1f7a3e",
        "#946200",
        "#5b6472",
    ];

    public static readonly IReadOnlyList<string> FillSwatches =
    [
        "transparent",
        BrulionThemeTokens.Nocny2BgPane,
        "#2a1715",
        "#122433",
        "#142b1d",
        BrulionThemeTokens.Papier2BgPane,
    ];
}

public sealed class BrulionDrawingDocument
{
    public const int MaxUndoHistory = 100;

    private List<BrulionDrawingElement> _elements = [];
    private readonly Stack<List<BrulionDrawingElement>> _undoStack = new();
    private readonly Stack<List<BrulionDrawingElement>> _redoStack = new();
    private int _nextId = 1;

    public BrulionDrawingTool ActiveTool { get; set; } = BrulionDrawingTool.Pen;
    public string StrokeColor { get; set; } = BrulionThemeTokens.Nocny2Accent;
    public string FillColor { get; set; } = "transparent";
    public double StrokeWidth { get; set; } = 2.0;
    public string BackgroundHex { get; set; } = BrulionThemeTokens.Nocny2BgPane;
    public string? SelectedElementId { get; private set; }
    public bool IsDirty { get; private set; }

    public IReadOnlyList<BrulionDrawingElement> Elements => _elements;
    public bool CanUndo => _undoStack.Count > 0;
    public bool CanRedo => _redoStack.Count > 0;

    public BrulionDrawingElement? SelectedElement =>
        string.IsNullOrEmpty(SelectedElementId)
            ? null
            : _elements.FirstOrDefault(e => string.Equals(e.Id, SelectedElementId, StringComparison.Ordinal));

    public void MarkClean() => IsDirty = false;

    public void Reset(string backgroundHex = BrulionThemeTokens.Nocny2BgPane)
    {
        _elements = [];
        _undoStack.Clear();
        _redoStack.Clear();
        _nextId = 1;
        SelectedElementId = null;
        BackgroundHex = string.IsNullOrWhiteSpace(backgroundHex) ? BrulionThemeTokens.Nocny2BgPane : backgroundHex;
        IsDirty = false;
    }

    public BrulionDrawingElement AddFreehandStroke(IReadOnlyList<BrulionStrokePoint> points)
    {
        if (points is null || points.Count == 0)
        {
            throw new ArgumentException("Freehand stroke requires at least 1 point.", nameof(points));
        }
        PushUndoSnapshot();
        double minX = points[0].X, minY = points[0].Y;
        double maxX = minX, maxY = minY;
        for (int i = 1; i < points.Count; i++)
        {
            if (points[i].X < minX) minX = points[i].X;
            if (points[i].Y < minY) minY = points[i].Y;
            if (points[i].X > maxX) maxX = points[i].X;
            if (points[i].Y > maxY) maxY = points[i].Y;
        }
        var rel = new List<BrulionDrawingPoint>(points.Count);
        foreach (BrulionStrokePoint p in points)
        {
            rel.Add(new BrulionDrawingPoint(p.X - minX, p.Y - minY, 0.5));
        }
        var el = new BrulionDrawingElement(
            NextId("stroke"), BrulionDrawingElementKind.Freedraw,
            minX, minY, Math.Max(0.0, maxX - minX), Math.Max(0.0, maxY - minY),
            rel, StrokeColor, "transparent", SanitizeStrokeWidth(StrokeWidth));
        _elements.Add(el);
        SelectedElementId = el.Id;
        IsDirty = true;
        return el;
    }

    public BrulionDrawingElement AddRect(double x, double y, double width, double height) =>
        AddBoxShape(BrulionDrawingElementKind.Rectangle, "rect", x, y, width, height);

    public BrulionDrawingElement AddEllipse(double x, double y, double width, double height) =>
        AddBoxShape(BrulionDrawingElementKind.Ellipse, "ellipse", x, y, width, height);

    public BrulionDrawingElement AddArrow(double x1, double y1, double x2, double y2)
    {
        PushUndoSnapshot();
        double minX = Math.Min(x1, x2);
        double minY = Math.Min(y1, y2);
        double width = Math.Abs(x2 - x1);
        double height = Math.Abs(y2 - y1);
        var el = new BrulionDrawingElement(
            NextId("arrow"), BrulionDrawingElementKind.Arrow,
            minX, minY, width, height,
            [new BrulionDrawingPoint(x1 - minX, y1 - minY, 0.5), new BrulionDrawingPoint(x2 - minX, y2 - minY, 0.5)],
            StrokeColor, FillColor, SanitizeStrokeWidth(StrokeWidth));
        _elements.Add(el);
        SelectedElementId = el.Id;
        IsDirty = true;
        return el;
    }

    public BrulionDrawingElement AddText(double x, double y, string text)
    {
        if (string.IsNullOrWhiteSpace(text))
        {
            throw new ArgumentException("Text element requires non-empty text.", nameof(text));
        }
        PushUndoSnapshot();
        double estWidth = Math.Max(48.0, text.Length * 9.0);
        var el = new BrulionDrawingElement(
            NextId("text"), BrulionDrawingElementKind.Text,
            x, y, estWidth, 24.0,
            [], StrokeColor, "transparent", SanitizeStrokeWidth(StrokeWidth), 100, text);
        _elements.Add(el);
        SelectedElementId = el.Id;
        IsDirty = true;
        return el;
    }

    public BrulionDrawingElement? SelectElementAt(double x, double y)
    {
        for (int i = _elements.Count - 1; i >= 0; i--)
        {
            if (_elements[i].HitTest(x, y))
            {
                SelectedElementId = _elements[i].Id;
                return _elements[i];
            }
        }
        SelectedElementId = null;
        return null;
    }

    public bool SelectElementById(string? id)
    {
        if (string.IsNullOrWhiteSpace(id))
        {
            SelectedElementId = null;
            return false;
        }
        bool exists = _elements.Any(e => string.Equals(e.Id, id, StringComparison.Ordinal));
        SelectedElementId = exists ? id : null;
        return exists;
    }

    public bool MoveSelected(double dx, double dy)
    {
        if (string.IsNullOrEmpty(SelectedElementId) || !double.IsFinite(dx) || !double.IsFinite(dy))
        {
            return false;
        }
        int idx = _elements.FindIndex(e => string.Equals(e.Id, SelectedElementId, StringComparison.Ordinal));
        if (idx < 0)
        {
            return false;
        }
        PushUndoSnapshot();
        BrulionDrawingElement cur = _elements[idx];
        _elements[idx] = cur with { X = cur.X + dx, Y = cur.Y + dy };
        IsDirty = true;
        return true;
    }

    public bool DeleteSelected()
    {
        if (string.IsNullOrEmpty(SelectedElementId))
        {
            return false;
        }
        int idx = _elements.FindIndex(e => string.Equals(e.Id, SelectedElementId, StringComparison.Ordinal));
        if (idx < 0)
        {
            return false;
        }
        PushUndoSnapshot();
        _elements.RemoveAt(idx);
        SelectedElementId = null;
        IsDirty = true;
        return true;
    }

    public bool Undo()
    {
        if (_undoStack.Count == 0)
        {
            return false;
        }
        _redoStack.Push(CloneElements(_elements));
        _elements = _undoStack.Pop();
        if (SelectedElementId is not null && !_elements.Any(e => e.Id == SelectedElementId))
        {
            SelectedElementId = null;
        }
        IsDirty = true;
        return true;
    }

    public bool Redo()
    {
        if (_redoStack.Count == 0)
        {
            return false;
        }
        _undoStack.Push(CloneElements(_elements));
        _elements = _redoStack.Pop();
        if (SelectedElementId is not null && !_elements.Any(e => e.Id == SelectedElementId))
        {
            SelectedElementId = null;
        }
        IsDirty = true;
        return true;
    }

    /// <summary>Canonical Brulion <c>.drawing.json</c> matching Blood <c>brulion_canvas::drawing.blood</c>.</summary>
    public string SerializeBrulionDrawingJson()
    {
        var sb = new StringBuilder(256 + _elements.Count * 160);
        sb.Append("{\"version\":1,\"background\":\"");
        sb.Append(BrulionViewModel.EscapeJson(BackgroundHex));
        sb.Append("\",\"elements\":[");
        for (int i = 0; i < _elements.Count; i++)
        {
            if (i > 0) sb.Append(',');
            AppendElementJson(sb, _elements[i], excalidrawFormat: false);
        }
        sb.Append("]}");
        return sb.ToString();
    }

    /// <summary>Excalidraw v2 compatible JSON preserving Polish UTF-8 (<c>ąćęłńóśźż</c>).</summary>
    public string SerializeExcalidrawJson()
    {
        var sb = new StringBuilder(320 + _elements.Count * 192);
        sb.Append("{\"type\":\"excalidraw\",\"version\":2,\"source\":\"brulion-winui3\",\"elements\":[");
        for (int i = 0; i < _elements.Count; i++)
        {
            if (i > 0) sb.Append(',');
            AppendElementJson(sb, _elements[i], excalidrawFormat: true);
        }
        sb.Append("],\"appState\":{\"viewBackgroundColor\":\"");
        sb.Append(BrulionViewModel.EscapeJson(BackgroundHex));
        sb.Append("\"}}");
        return sb.ToString();
    }

    public (bool Ok, string ErrorMessage) LoadFromJson(string? json)
    {
        if (string.IsNullOrWhiteSpace(json))
        {
            return (false, "Drawing JSON is empty.");
        }
        try
        {
            using JsonDocument doc = JsonDocument.Parse(json);
            JsonElement root = doc.RootElement;
            if (root.ValueKind != JsonValueKind.Object)
            {
                return (false, "Drawing JSON root must be an object.");
            }

            string bg = BackgroundHex;
            if (root.TryGetProperty("background", out JsonElement bgEl) && bgEl.ValueKind == JsonValueKind.String)
            {
                bg = bgEl.GetString() ?? bg;
            }
            else if (root.TryGetProperty("appState", out JsonElement appState)
                && appState.ValueKind == JsonValueKind.Object
                && appState.TryGetProperty("viewBackgroundColor", out JsonElement vbg)
                && vbg.ValueKind == JsonValueKind.String)
            {
                bg = vbg.GetString() ?? bg;
            }

            var loaded = new List<BrulionDrawingElement>();
            if (root.TryGetProperty("elements", out JsonElement elems) && elems.ValueKind == JsonValueKind.Array)
            {
                foreach (JsonElement el in elems.EnumerateArray())
                {
                    if (el.ValueKind != JsonValueKind.Object) continue;
                    if (el.TryGetProperty("isDeleted", out JsonElement del) && del.ValueKind == JsonValueKind.True)
                    {
                        continue;
                    }
                    string id = el.TryGetProperty("id", out JsonElement idEl) && idEl.ValueKind == JsonValueKind.String
                        ? idEl.GetString() ?? NextId("el")
                        : NextId("el");
                    string typeStr = el.TryGetProperty("type", out JsonElement tEl) && tEl.ValueKind == JsonValueKind.String
                        ? tEl.GetString() ?? string.Empty
                        : string.Empty;
                    if (!TryParseKind(typeStr, out BrulionDrawingElementKind kind))
                    {
                        continue;
                    }
                    double x = ReadFiniteDouble(el, "x", 0.0);
                    double y = ReadFiniteDouble(el, "y", 0.0);
                    double w = Math.Max(0.0, ReadFiniteDouble(el, "width", 0.0));
                    double h = Math.Max(0.0, ReadFiniteDouble(el, "height", 0.0));
                    double sw = SanitizeStrokeWidth(ReadFiniteDouble(el, "strokeWidth", 2.0));
                    int opacity = (int)Math.Clamp(ReadFiniteDouble(el, "opacity", 100.0), 0.0, 100.0);
                    double angle = ReadFiniteDouble(el, "angle", 0.0);
                    string strokeColor = ReadString(el, "strokeColor", BrulionThemeTokens.Nocny2Fg);
                    string fillColor = ReadString(el, "backgroundColor", "transparent");
                    string text = ReadString(el, "text", string.Empty);

                    var pts = new List<BrulionDrawingPoint>();
                    if (el.TryGetProperty("points", out JsonElement ptsEl) && ptsEl.ValueKind == JsonValueKind.Array)
                    {
                        foreach (JsonElement p in ptsEl.EnumerateArray())
                        {
                            if (p.ValueKind == JsonValueKind.Array && p.GetArrayLength() >= 2)
                            {
                                double px = p[0].GetDouble();
                                double py = p[1].GetDouble();
                                if (double.IsFinite(px) && double.IsFinite(py))
                                {
                                    pts.Add(new BrulionDrawingPoint(px, py, 0.5));
                                }
                            }
                            else if (p.ValueKind == JsonValueKind.Object)
                            {
                                double px = ReadFiniteDouble(p, "x", 0.0);
                                double py = ReadFiniteDouble(p, "y", 0.0);
                                double pr = Math.Clamp(ReadFiniteDouble(p, "pressure", 0.5), 0.0, 1.0);
                                pts.Add(new BrulionDrawingPoint(px, py, pr));
                            }
                        }
                    }

                    // Ensure Blood invariants on load
                    if (kind == BrulionDrawingElementKind.Freedraw && pts.Count == 0)
                    {
                        pts.Add(new BrulionDrawingPoint(0.0, 0.0, 0.5));
                    }
                    else if (kind is BrulionDrawingElementKind.Line or BrulionDrawingElementKind.Arrow && pts.Count < 2)
                    {
                        pts.Clear();
                        pts.Add(new BrulionDrawingPoint(0.0, 0.0, 0.5));
                        pts.Add(new BrulionDrawingPoint(w, h, 0.5));
                    }

                    loaded.Add(new BrulionDrawingElement(id, kind, x, y, w, h, pts, strokeColor, fillColor, sw, opacity, text, angle));
                }
            }

            _elements = loaded;
            BackgroundHex = bg;
            _undoStack.Clear();
            _redoStack.Clear();
            SelectedElementId = null;
            IsDirty = false;
            return (true, string.Empty);
        }
        catch (Exception ex) when (ex is JsonException or InvalidOperationException or FormatException)
        {
            return (false, $"Invalid drawing JSON: {ex.Message}");
        }
    }

    private BrulionDrawingElement AddBoxShape(BrulionDrawingElementKind kind, string prefix, double x, double y, double width, double height)
    {
        PushUndoSnapshot();
        double normX = width < 0.0 ? x + width : x;
        double normY = height < 0.0 ? y + height : y;
        double normW = Math.Max(4.0, Math.Abs(width));
        double normH = Math.Max(4.0, Math.Abs(height));
        var el = new BrulionDrawingElement(
            NextId(prefix), kind, normX, normY, normW, normH,
            [], StrokeColor, FillColor, SanitizeStrokeWidth(StrokeWidth));
        _elements.Add(el);
        SelectedElementId = el.Id;
        IsDirty = true;
        return el;
    }

    private void PushUndoSnapshot()
    {
        if (_undoStack.Count >= MaxUndoHistory)
        {
            List<BrulionDrawingElement>[] items = _undoStack.ToArray();
            _undoStack.Clear();
            for (int i = items.Length - 2; i >= 0; i--)
            {
                _undoStack.Push(items[i]);
            }
        }
        _undoStack.Push(CloneElements(_elements));
        _redoStack.Clear();
    }

    private static List<BrulionDrawingElement> CloneElements(List<BrulionDrawingElement> src) =>
        new(src);

    private string NextId(string prefix)
    {
        while (true)
        {
            string candidate = $"{prefix}-{_nextId++}";
            if (!_elements.Any(e => string.Equals(e.Id, candidate, StringComparison.Ordinal)))
            {
                return candidate;
            }
        }
    }

    private static double SanitizeStrokeWidth(double w) =>
        double.IsFinite(w) ? Math.Clamp(w, 0.5, 200.0) : 2.0;

    private static void AppendElementJson(StringBuilder sb, BrulionDrawingElement e, bool excalidrawFormat)
    {
        sb.Append("{\"id\":\"");
        sb.Append(BrulionViewModel.EscapeJson(e.Id));
        sb.Append("\",\"type\":\"");
        sb.Append(e.KindWireName);
        sb.Append("\",\"x\":");
        sb.Append(e.X.ToString(CultureInfo.InvariantCulture));
        sb.Append(",\"y\":");
        sb.Append(e.Y.ToString(CultureInfo.InvariantCulture));
        sb.Append(",\"width\":");
        sb.Append(e.Width.ToString(CultureInfo.InvariantCulture));
        sb.Append(",\"height\":");
        sb.Append(e.Height.ToString(CultureInfo.InvariantCulture));
        sb.Append(",\"strokeColor\":\"");
        sb.Append(BrulionViewModel.EscapeJson(e.StrokeColor));
        sb.Append("\",\"backgroundColor\":\"");
        sb.Append(BrulionViewModel.EscapeJson(e.BackgroundColor));
        sb.Append("\",\"strokeWidth\":");
        sb.Append(e.StrokeWidth.ToString(CultureInfo.InvariantCulture));
        sb.Append(",\"opacity\":");
        sb.Append(e.Opacity.ToString(CultureInfo.InvariantCulture));
        sb.Append(",\"angle\":");
        sb.Append(e.Angle.ToString(CultureInfo.InvariantCulture));
        if (excalidrawFormat)
        {
            sb.Append(",\"isDeleted\":false");
        }
        if (!string.IsNullOrEmpty(e.Text) || e.Kind == BrulionDrawingElementKind.Text)
        {
            sb.Append(",\"text\":\"");
            sb.Append(BrulionViewModel.EscapeJson(e.Text));
            sb.Append('"');
            if (excalidrawFormat)
            {
                sb.Append(",\"fontSize\":16");
            }
        }
        if (e.Points.Count > 0)
        {
            sb.Append(",\"points\":[");
            for (int p = 0; p < e.Points.Count; p++)
            {
                if (p > 0) sb.Append(',');
                if (excalidrawFormat)
                {
                    sb.Append('[');
                    sb.Append(e.Points[p].X.ToString(CultureInfo.InvariantCulture));
                    sb.Append(',');
                    sb.Append(e.Points[p].Y.ToString(CultureInfo.InvariantCulture));
                    sb.Append(']');
                }
                else
                {
                    sb.Append("{\"x\":");
                    sb.Append(e.Points[p].X.ToString(CultureInfo.InvariantCulture));
                    sb.Append(",\"y\":");
                    sb.Append(e.Points[p].Y.ToString(CultureInfo.InvariantCulture));
                    sb.Append(",\"pressure\":");
                    sb.Append(e.Points[p].Pressure.ToString(CultureInfo.InvariantCulture));
                    sb.Append('}');
                }
            }
            sb.Append(']');
        }
        else if (excalidrawFormat && e.Kind is BrulionDrawingElementKind.Line or BrulionDrawingElementKind.Arrow)
        {
            sb.Append(",\"points\":[[0,0],[");
            sb.Append(e.Width.ToString(CultureInfo.InvariantCulture));
            sb.Append(',');
            sb.Append(e.Height.ToString(CultureInfo.InvariantCulture));
            sb.Append("]]");
        }
        sb.Append('}');
    }

    private static bool TryParseKind(string raw, out BrulionDrawingElementKind kind)
    {
        switch (raw.Trim().ToLowerInvariant())
        {
            case "freedraw": kind = BrulionDrawingElementKind.Freedraw; return true;
            case "rectangle": kind = BrulionDrawingElementKind.Rectangle; return true;
            case "ellipse": kind = BrulionDrawingElementKind.Ellipse; return true;
            case "diamond": kind = BrulionDrawingElementKind.Diamond; return true;
            case "line": kind = BrulionDrawingElementKind.Line; return true;
            case "arrow": kind = BrulionDrawingElementKind.Arrow; return true;
            case "text": kind = BrulionDrawingElementKind.Text; return true;
            default: kind = BrulionDrawingElementKind.Freedraw; return false;
        }
    }

    private static double ReadFiniteDouble(JsonElement el, string prop, double fallback)
    {
        if (el.TryGetProperty(prop, out JsonElement p) && p.ValueKind == JsonValueKind.Number && p.TryGetDouble(out double d) && double.IsFinite(d))
        {
            return d;
        }
        return fallback;
    }

    private static string ReadString(JsonElement el, string prop, string fallback) =>
        el.TryGetProperty(prop, out JsonElement p) && p.ValueKind == JsonValueKind.String
            ? p.GetString() ?? fallback
            : fallback;
}

// =============================================================================
// Code Mode Git-Diff Viewer & Host-Wired PTY Models
// =============================================================================

public enum BrulionDiffLineKind
{
    Context = 0,
    Added = 1,
    Removed = 2,
    HunkHeader = 3,
    FileHeader = 4,
    Meta = 5,
}

public sealed record BrulionDiffLine(
    BrulionDiffLineKind Kind,
    int? OldLine,
    int? NewLine,
    string Prefix,
    string Text)
{
    public string FormattedLine => Kind switch
    {
        BrulionDiffLineKind.HunkHeader or BrulionDiffLineKind.FileHeader or BrulionDiffLineKind.Meta => Text,
        _ => $"{(OldLine?.ToString(CultureInfo.InvariantCulture) ?? " "),4} {(NewLine?.ToString(CultureInfo.InvariantCulture) ?? " "),4} {Prefix}{Text}",
    };

    public string KindLabel => Kind.ToString().ToLowerInvariant();
}

public sealed record BrulionDiffHunk(
    string Header,
    int OldStart,
    int OldCount,
    int NewStart,
    int NewCount,
    IReadOnlyList<BrulionDiffLine> Lines);

public sealed record BrulionDiffFile(
    string OldPath,
    string NewPath,
    string Status,
    int Additions,
    int Deletions,
    IReadOnlyList<BrulionDiffHunk> Hunks,
    IReadOnlyList<BrulionDiffLine> AllLines)
{
    public string DisplayPath => !string.IsNullOrWhiteSpace(NewPath) && NewPath != "/dev/null"
        ? NewPath
        : OldPath;

    public string StatsLabel => $"+{Additions} −{Deletions}";
    public string SummaryLine => $"{DisplayPath} ({Status}, {StatsLabel})";
}

public static class BrulionGitDiffParser
{
    public static List<BrulionDiffFile> Parse(string? unifiedDiff)
    {
        var files = new List<BrulionDiffFile>();
        if (string.IsNullOrWhiteSpace(unifiedDiff))
        {
            return files;
        }

        string text = unifiedDiff;
        if (text.TrimStart().StartsWith('{'))
        {
            try
            {
                using JsonDocument doc = JsonDocument.Parse(text);
                if (doc.RootElement.ValueKind == JsonValueKind.Object)
                {
                    if (doc.RootElement.TryGetProperty("diff", out JsonElement dEl) && dEl.ValueKind == JsonValueKind.String)
                    {
                        text = dEl.GetString() ?? string.Empty;
                    }
                    else if (doc.RootElement.TryGetProperty("patch", out JsonElement pEl) && pEl.ValueKind == JsonValueKind.String)
                    {
                        text = pEl.GetString() ?? string.Empty;
                    }
                }
            }
            catch (JsonException)
            {
                // Keep raw text as-is.
            }
        }

        string[] rawLines = text.Replace("\r\n", "\n", StringComparison.Ordinal).Replace('\r', '\n').Split('\n');

        string oldPath = string.Empty;
        string newPath = string.Empty;
        string status = "modified";
        int additions = 0;
        int deletions = 0;
        var hunks = new List<BrulionDiffHunk>();
        var allLines = new List<BrulionDiffLine>();
        List<BrulionDiffLine>? currentHunkLines = null;
        string currentHunkHeader = string.Empty;
        int hOldStart = 0, hOldCount = 0, hNewStart = 0, hNewCount = 0;
        int curOld = 0, curNew = 0;
        bool inFile = false;

        void FlushHunk()
        {
            if (currentHunkLines is not null)
            {
                hunks.Add(new BrulionDiffHunk(currentHunkHeader, hOldStart, hOldCount, hNewStart, hNewCount, currentHunkLines));
                currentHunkLines = null;
            }
        }

        void FlushFile()
        {
            FlushHunk();
            if (inFile && (!string.IsNullOrWhiteSpace(oldPath) || !string.IsNullOrWhiteSpace(newPath) || allLines.Count > 0))
            {
                files.Add(new BrulionDiffFile(oldPath, newPath, status, additions, deletions, hunks.ToList(), allLines.ToList()));
            }
            oldPath = string.Empty;
            newPath = string.Empty;
            status = "modified";
            additions = 0;
            deletions = 0;
            hunks.Clear();
            allLines.Clear();
            inFile = false;
        }

        for (int i = 0; i < rawLines.Length; i++)
        {
            string line = rawLines[i];

            if (line.StartsWith("diff --git ", StringComparison.Ordinal))
            {
                FlushFile();
                inFile = true;
                (oldPath, newPath) = ParseDiffGitHeader(line);
                allLines.Add(new BrulionDiffLine(BrulionDiffLineKind.FileHeader, null, null, string.Empty, line));
                continue;
            }

            if (line.StartsWith("new file mode", StringComparison.Ordinal))
            {
                inFile = true;
                status = "added";
                allLines.Add(new BrulionDiffLine(BrulionDiffLineKind.Meta, null, null, string.Empty, line));
                continue;
            }

            if (line.StartsWith("deleted file mode", StringComparison.Ordinal))
            {
                inFile = true;
                status = "deleted";
                allLines.Add(new BrulionDiffLine(BrulionDiffLineKind.Meta, null, null, string.Empty, line));
                continue;
            }

            if (line.StartsWith("--- ", StringComparison.Ordinal))
            {
                if (!inFile && currentHunkLines is null)
                {
                    inFile = true;
                }
                string p = StripDiffPrefix(line[4..].Trim(), "a/");
                if (string.IsNullOrWhiteSpace(oldPath)) oldPath = p;
                if (p == "/dev/null") status = "added";
                allLines.Add(new BrulionDiffLine(BrulionDiffLineKind.Meta, null, null, string.Empty, line));
                continue;
            }

            if (line.StartsWith("+++ ", StringComparison.Ordinal))
            {
                inFile = true;
                string p = StripDiffPrefix(line[4..].Trim(), "b/");
                if (string.IsNullOrWhiteSpace(newPath)) newPath = p;
                if (p == "/dev/null") status = "deleted";
                allLines.Add(new BrulionDiffLine(BrulionDiffLineKind.Meta, null, null, string.Empty, line));
                continue;
            }

            if (line.StartsWith("@@ ", StringComparison.Ordinal))
            {
                FlushHunk();
                inFile = true;
                currentHunkHeader = line;
                (hOldStart, hOldCount, hNewStart, hNewCount) = ParseHunkHeader(line);
                curOld = hOldStart;
                curNew = hNewStart;
                currentHunkLines = [];
                var hdrLine = new BrulionDiffLine(BrulionDiffLineKind.HunkHeader, null, null, string.Empty, line);
                allLines.Add(hdrLine);
                continue;
            }

            if (currentHunkLines is not null)
            {
                if (line.StartsWith("+", StringComparison.Ordinal))
                {
                    var dl = new BrulionDiffLine(BrulionDiffLineKind.Added, null, curNew++, "+", line[1..]);
                    currentHunkLines.Add(dl);
                    allLines.Add(dl);
                    additions++;
                }
                else if (line.StartsWith("-", StringComparison.Ordinal))
                {
                    var dl = new BrulionDiffLine(BrulionDiffLineKind.Removed, curOld++, null, "-", line[1..]);
                    currentHunkLines.Add(dl);
                    allLines.Add(dl);
                    deletions++;
                }
                else if (line.StartsWith(" ", StringComparison.Ordinal))
                {
                    var dl = new BrulionDiffLine(BrulionDiffLineKind.Context, curOld++, curNew++, " ", line[1..]);
                    currentHunkLines.Add(dl);
                    allLines.Add(dl);
                }
                else if (line.StartsWith("\\", StringComparison.Ordinal))
                {
                    var dl = new BrulionDiffLine(BrulionDiffLineKind.Meta, null, null, string.Empty, line);
                    currentHunkLines.Add(dl);
                    allLines.Add(dl);
                }
                continue;
            }

            if (inFile && (line.StartsWith("Binary files ", StringComparison.Ordinal) || line.StartsWith("index ", StringComparison.Ordinal)))
            {
                allLines.Add(new BrulionDiffLine(BrulionDiffLineKind.Meta, null, null, string.Empty, line));
            }
        }

        FlushFile();
        return files;
    }

    private static (string OldPath, string NewPath) ParseDiffGitHeader(string line)
    {
        string rest = line["diff --git ".Length..].Trim();
        int split = rest.IndexOf(" b/", StringComparison.Ordinal);
        if (split > 0)
        {
            return (StripDiffPrefix(rest[..split].Trim(), "a/"), rest[(split + 3)..].Trim());
        }
        return (rest, rest);
    }

    private static string StripDiffPrefix(string path, string prefix) =>
        path.StartsWith(prefix, StringComparison.Ordinal) ? path[prefix.Length..] : path;

    private static (int OldStart, int OldCount, int NewStart, int NewCount) ParseHunkHeader(string header)
    {
        int firstAt = header.IndexOf("@@", StringComparison.Ordinal);
        int secondAt = firstAt >= 0 ? header.IndexOf("@@", firstAt + 2, StringComparison.Ordinal) : -1;
        if (firstAt < 0 || secondAt <= firstAt)
        {
            return (1, 0, 1, 0);
        }
        string rangePart = header[(firstAt + 2)..secondAt].Trim();
        string[] parts = rangePart.Split(' ', StringSplitOptions.RemoveEmptyEntries);
        (int oldS, int oldC) = parts.Length >= 1 ? ParseRange(parts[0], '-') : (1, 0);
        (int newS, int newC) = parts.Length >= 2 ? ParseRange(parts[1], '+') : (1, 0);
        return (oldS, oldC, newS, newC);
    }

    private static (int Start, int Count) ParseRange(string token, char sign)
    {
        string stripped = token.StartsWith(sign) ? token[1..] : token;
        int comma = stripped.IndexOf(',');
        if (comma < 0)
        {
            return int.TryParse(stripped, NumberStyles.Integer, CultureInfo.InvariantCulture, out int s)
                ? (s, 1)
                : (1, 0);
        }
        int start = int.TryParse(stripped[..comma], NumberStyles.Integer, CultureInfo.InvariantCulture, out int st) ? st : 1;
        int count = int.TryParse(stripped[(comma + 1)..], NumberStyles.Integer, CultureInfo.InvariantCulture, out int ct) ? ct : 0;
        return (start, count);
    }
}

public enum BrulionPtySessionState
{
    Closed = 0,
    Open = 1,
    Unavailable = 2,
    Error = 3,
}

public sealed record BrulionPtyLine(ulong Seq, string Stream, string Text)
{
    public string FormattedLine => string.IsNullOrWhiteSpace(Stream) || Stream == "stdout"
        ? Text
        : $"[{Stream}] {Text}";
}

public static class BrulionWave2Errors
{
    public static string FormatPtyError(string errorCode, string rawMessage, string? locale)
    {
        string loc = BrulionRegistries.NormalizeLocale(locale);
        return errorCode switch
        {
            "host_pty_required" or "host_process_runtime_required" => loc switch
            {
                "pl" => "Interaktywny terminal PTY wymaga podłączonego modułu hosta Rust FFI (host_pty_required).",
                "de" => "Das interaktive PTY-Terminal erfordert die verbundene Rust-FFI-Hostlaufzeit (host_pty_required).",
                _ => "Interactive PTY terminal requires an attached Rust FFI host runtime (host_pty_required).",
            },
            "pty_not_open" => loc switch
            {
                "pl" => "Brak aktywnej sesji PTY — otwórz terminal przed wysłaniem polecenia.",
                "de" => "Keine aktive PTY-Sitzung — öffnen Sie zuerst das Terminal.",
                _ => "No active PTY session — open a terminal session first.",
            },
            _ => string.IsNullOrWhiteSpace(rawMessage)
                ? loc switch
                {
                    "pl" => $"Błąd sesji PTY ({errorCode}).",
                    "de" => $"PTY-Sitzungsfehler ({errorCode}).",
                    _ => $"PTY session error ({errorCode}).",
                }
                : $"{rawMessage} ({errorCode})",
        };
    }

    public static string FormatExtensionError(string errorCode, string rawMessage, string? locale)
    {
        string loc = BrulionRegistries.NormalizeLocale(locale);
        return errorCode switch
        {
            "host_sandbox_vm_required" => loc switch
            {
                "pl" => "Uruchomienie tego rozszerzenia wymaga piaskownicy hosta Luau/WASM (host_sandbox_vm_required).",
                "de" => "Diese Erweiterung erfordert die Host-Sandbox (Luau/WASM) (host_sandbox_vm_required).",
                _ => "Running this extension requires the host Luau/WASM sandbox runtime (host_sandbox_vm_required).",
            },
            "view_tree_max_depth_exceeded" => loc switch
            {
                "pl" => "Widok rozszerzenia przekroczył maksymalną głębokość zagnieżdżenia (16).",
                "de" => "Die Erweiterungsansicht hat die maximale Verschachtelungstiefe (16) überschritten.",
                _ => "Extension ViewTree exceeded the maximum nesting depth (16).",
            },
            "view_tree_unsafe_link" => loc switch
            {
                "pl" => "Zablokowano niebezpieczny odnośnik w widoku rozszerzenia.",
                "de" => "Unsicherer Link in der Erweiterungsansicht wurde blockiert.",
                _ => "Unsafe link in extension ViewTree was blocked by security policy.",
            },
            _ => string.IsNullOrWhiteSpace(rawMessage)
                ? loc switch
                {
                    "pl" => $"Błąd widoku rozszerzenia ({errorCode}).",
                    "de" => $"Fehler der Erweiterungsansicht ({errorCode}).",
                    _ => $"Extension view error ({errorCode}).",
                }
                : $"{rawMessage} ({errorCode})",
        };
    }

    public static string FormatCanvasSaveError(string rawMessage, string? locale)
    {
        string loc = BrulionRegistries.NormalizeLocale(locale);
        return loc switch
        {
            "pl" => string.IsNullOrWhiteSpace(rawMessage)
                ? "Nie udało się zapisać tablicy Canvas. Niezapisane zmiany zostały zachowane."
                : $"Nie udało się zapisać tablicy Canvas: {rawMessage}. Niezapisane zmiany zostały zachowane.",
            "de" => string.IsNullOrWhiteSpace(rawMessage)
                ? "Canvas konnte nicht gespeichert werden. Ungespeicherte Änderungen bleiben erhalten."
                : $"Canvas konnte nicht gespeichert werden: {rawMessage}. Ungespeicherte Änderungen bleiben erhalten.",
            _ => string.IsNullOrWhiteSpace(rawMessage)
                ? "Could not save Canvas board. Unsaved changes were preserved."
                : $"Could not save Canvas board: {rawMessage}. Unsaved changes were preserved.",
        };
    }

    public static string FormatUnsafeLinkError(string target, string? locale)
    {
        string loc = BrulionRegistries.NormalizeLocale(locale);
        return loc switch
        {
            "pl" => $"Zablokowano niebezpieczny lub nieprawidłowy odnośnik: {target}",
            "de" => $"Unsicherer oder ungültiger Link blockiert: {target}",
            _ => $"Blocked disallowed or invalid link target: {target}",
        };
    }
}
