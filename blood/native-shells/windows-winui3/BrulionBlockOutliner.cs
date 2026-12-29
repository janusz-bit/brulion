using System;
using System.Collections.Generic;
using System.Linq;
using System.Text;

namespace Brulion.WinUI;

/// <summary>Structured Markdown block kind recognized by the WinUI 3 interactive outliner.</summary>
public enum BrulionBlockKind
{
    Paragraph,
    Heading,
    Bullet,
    Ordered,
    Task,
    Quote,
    Callout,
    CodeFence,
    Table,
    Math,
    Frontmatter,
    HorizontalRule,
    Blank,
}

/// <summary>Inline Markdown span kind recognized inside a block node.</summary>
public enum BrulionInlineSpanKind
{
    Text,
    Bold,
    Italic,
    Code,
    Wikilink,
    Tag,
    Link,
    BlockRef,
}

/// <summary>One parsed inline Markdown token preserving original text, display label, and link target.</summary>
public sealed record BrulionInlineSpan(
    BrulionInlineSpanKind Kind,
    string RawText,
    string DisplayText,
    string Target)
{
    public bool IsClickable => Kind is BrulionInlineSpanKind.Wikilink
        or BrulionInlineSpanKind.Tag
        or BrulionInlineSpanKind.Link
        or BrulionInlineSpanKind.BlockRef;

    public string ChipLabel => Kind switch
    {
        BrulionInlineSpanKind.Wikilink => $"[[{DisplayText}]]",
        BrulionInlineSpanKind.Tag => Target.StartsWith('#') ? Target : $"#{Target}",
        BrulionInlineSpanKind.Link => DisplayText,
        BrulionInlineSpanKind.BlockRef => RawText,
        _ => DisplayText,
    };

    public string KindLabel => Kind switch
    {
        BrulionInlineSpanKind.Wikilink => "wikilink",
        BrulionInlineSpanKind.Tag => "tag",
        BrulionInlineSpanKind.Link => "link",
        BrulionInlineSpanKind.BlockRef => "block-ref",
        BrulionInlineSpanKind.Bold => "bold",
        BrulionInlineSpanKind.Italic => "italic",
        BrulionInlineSpanKind.Code => "code",
        _ => "text",
    };
}

/// <summary>One parsed block node in a Markdown note with lossless round-trip metadata.</summary>
public sealed record BrulionBlockNode(
    string Id,
    int Index,
    int LineIndex,
    int LineCount,
    BrulionBlockKind Kind,
    int IndentLevel,
    string IndentPrefix,
    string Prefix,
    string Marker,
    int HeadingLevel,
    bool IsChecked,
    string Content,
    string RawBlock,
    bool IsCollapsed,
    bool HasChildren,
    IReadOnlyList<BrulionInlineSpan> InlineSpans)
{
    public double IndentPixels => IndentLevel * 18.0;

    public bool IsTask => Kind == BrulionBlockKind.Task;

    public bool IsFoldable => HasChildren || Kind is BrulionBlockKind.CodeFence
        or BrulionBlockKind.Frontmatter
        or BrulionBlockKind.Table
        or BrulionBlockKind.Math
        or BrulionBlockKind.Callout;

    public bool IsEditableSingleLine => Kind is not (BrulionBlockKind.CodeFence
        or BrulionBlockKind.Frontmatter
        or BrulionBlockKind.Table
        or BrulionBlockKind.Math
        or BrulionBlockKind.HorizontalRule
        or BrulionBlockKind.Blank);

    public string FoldGlyph => IsFoldable ? (IsCollapsed ? "▸" : "▾") : " ";

    public string KindGlyph => Kind switch
    {
        BrulionBlockKind.Heading => $"H{Math.Clamp(HeadingLevel, 1, 6)}",
        BrulionBlockKind.Bullet => "•",
        BrulionBlockKind.Ordered => string.IsNullOrWhiteSpace(Marker) ? "1." : Marker,
        BrulionBlockKind.Task => IsChecked ? "☑" : "☐",
        BrulionBlockKind.Quote => "│",
        BrulionBlockKind.Callout => "!",
        BrulionBlockKind.CodeFence => "<>",
        BrulionBlockKind.Table => "▦",
        BrulionBlockKind.Math => "∑",
        BrulionBlockKind.Frontmatter => "---",
        BrulionBlockKind.HorizontalRule => "―",
        BrulionBlockKind.Blank => string.Empty,
        _ => "¶",
    };

    public string DisplayText => Kind switch
    {
        BrulionBlockKind.Blank => string.Empty,
        BrulionBlockKind.HorizontalRule => "────────",
        BrulionBlockKind.Frontmatter => IsCollapsed ? "YAML frontmatter…" : Content,
        BrulionBlockKind.CodeFence => IsCollapsed ? (string.IsNullOrWhiteSpace(Marker) ? "Code block…" : $"Code ({Marker})…") : Content,
        BrulionBlockKind.Table => IsCollapsed ? "Table…" : Content,
        BrulionBlockKind.Math => IsCollapsed ? "Math block…" : Content,
        _ => Content,
    };

    public string DisplayLine => Kind switch
    {
        BrulionBlockKind.Blank => string.Empty,
        BrulionBlockKind.Heading => $"{new string(' ', IndentLevel * 2)}{KindGlyph} {DisplayText}",
        BrulionBlockKind.Task => $"{new string(' ', IndentLevel * 2)}{(IsChecked ? "[x]" : "[ ]")} {DisplayText}",
        BrulionBlockKind.Bullet => $"{new string(' ', IndentLevel * 2)}• {DisplayText}",
        BrulionBlockKind.Ordered => $"{new string(' ', IndentLevel * 2)}{Marker} {DisplayText}",
        BrulionBlockKind.Quote => $"{new string(' ', IndentLevel * 2)}│ {DisplayText}",
        BrulionBlockKind.Callout => $"{new string(' ', IndentLevel * 2)}! {Marker} {DisplayText}".TrimEnd(),
        _ => $"{new string(' ', IndentLevel * 2)}{DisplayText}",
    };

    public string AutomationId => $"outliner.block.{Index}";
}

/// <summary>Parsed Markdown document keeping exact line-ending style and trailing-newline state.</summary>
public sealed record BrulionParsedDocument(
    string LineEnding,
    bool EndsWithNewline,
    IReadOnlyList<BrulionBlockNode> Blocks);

/// <summary>
/// Pure C# Markdown block outliner parser, serializer, inline span parser, and structural editor.
/// Preserves Polish UTF-8 diacritics (<c>ąćęłńóśźż</c>), CRLF/LF line endings, and unknown syntax
/// losslessly through round-trip serialization.
/// </summary>
public static class BrulionBlockParser
{
    private const string DefaultIndentUnit = "  ";

    public static BrulionParsedDocument Parse(
        string? markdown,
        IReadOnlySet<string>? collapsedIds = null)
    {
        if (string.IsNullOrEmpty(markdown))
        {
            return new BrulionParsedDocument("\n", false, []);
        }

        string lineEnding = DetectLineEnding(markdown);
        bool endsWithNewline = markdown.EndsWith('\n') || markdown.EndsWith('\r');
        string[] lines = SplitLines(markdown, out _);

        var rawBlocks = new List<BrulionBlockNode>(lines.Length);
        int i = 0;

        // Leading YAML frontmatter block (`---` ... `---`)
        if (lines.Length > 0 && IsFrontmatterFence(lines[0]))
        {
            int endIdx = -1;
            for (int j = 1; j < lines.Length; j++)
            {
                if (IsFrontmatterFence(lines[j]) || string.Equals(lines[j].TrimEnd(), "...", StringComparison.Ordinal))
                {
                    endIdx = j;
                    break;
                }
            }
            if (endIdx > 0)
            {
                string raw = string.Join(lineEnding, lines[0..(endIdx + 1)]);
                string id = $"b-{rawBlocks.Count}";
                bool collapsed = collapsedIds is not null && collapsedIds.Contains(id);
                rawBlocks.Add(new BrulionBlockNode(
                    Id: id,
                    Index: rawBlocks.Count,
                    LineIndex: 0,
                    LineCount: endIdx + 1,
                    Kind: BrulionBlockKind.Frontmatter,
                    IndentLevel: 0,
                    IndentPrefix: string.Empty,
                    Prefix: "---",
                    Marker: "yaml",
                    HeadingLevel: 0,
                    IsChecked: false,
                    Content: raw,
                    RawBlock: raw,
                    IsCollapsed: collapsed,
                    HasChildren: false,
                    InlineSpans: [new BrulionInlineSpan(BrulionInlineSpanKind.Text, raw, raw, string.Empty)]));
                i = endIdx + 1;
            }
        }

        while (i < lines.Length)
        {
            string line = lines[i];
            string id = $"b-{rawBlocks.Count}";
            bool collapsed = collapsedIds is not null && collapsedIds.Contains(id);

            // Blank line
            if (string.IsNullOrWhiteSpace(line))
            {
                rawBlocks.Add(new BrulionBlockNode(
                    id, rawBlocks.Count, i, 1, BrulionBlockKind.Blank,
                    0, string.Empty, string.Empty, string.Empty, 0, false,
                    string.Empty, line, false, false, []));
                i++;
                continue;
            }

            (string indentPrefix, int indentLevel, string trimmed) = SplitIndent(line);

            // Code fence (``` or ~~~)
            if (TryParseCodeFenceOpen(trimmed, out char fenceChar, out int fenceLen, out string info))
            {
                int endIdx = i;
                for (int j = i + 1; j < lines.Length; j++)
                {
                    endIdx = j;
                    (_, _, string candidate) = SplitIndent(lines[j]);
                    if (IsCodeFenceClose(candidate, fenceChar, fenceLen))
                    {
                        break;
                    }
                }
                int count = endIdx - i + 1;
                string raw = string.Join(lineEnding, lines[i..(endIdx + 1)]);
                rawBlocks.Add(new BrulionBlockNode(
                    id, rawBlocks.Count, i, count, BrulionBlockKind.CodeFence,
                    indentLevel, indentPrefix, new string(fenceChar, fenceLen), info, 0, false,
                    raw, raw, collapsed, false,
                    [new BrulionInlineSpan(BrulionInlineSpanKind.Code, raw, raw, string.Empty)]));
                i = endIdx + 1;
                continue;
            }

            // Math block ($$ ... $$)
            if (trimmed.StartsWith("$$", StringComparison.Ordinal))
            {
                int endIdx = i;
                bool singleLineMath = trimmed.Length > 4 && trimmed.EndsWith("$$", StringComparison.Ordinal);
                if (!singleLineMath)
                {
                    for (int j = i + 1; j < lines.Length; j++)
                    {
                        endIdx = j;
                        (_, _, string candidate) = SplitIndent(lines[j]);
                        if (candidate.StartsWith("$$", StringComparison.Ordinal))
                        {
                            break;
                        }
                    }
                }
                int count = endIdx - i + 1;
                string raw = string.Join(lineEnding, lines[i..(endIdx + 1)]);
                rawBlocks.Add(new BrulionBlockNode(
                    id, rawBlocks.Count, i, count, BrulionBlockKind.Math,
                    indentLevel, indentPrefix, "$$", "$$", 0, false,
                    raw, raw, collapsed, false,
                    [new BrulionInlineSpan(BrulionInlineSpanKind.Text, raw, raw, string.Empty)]));
                i = endIdx + 1;
                continue;
            }

            // Horizontal rule (`---`, `***`, `___`)
            if (IsHorizontalRule(trimmed))
            {
                rawBlocks.Add(new BrulionBlockNode(
                    id, rawBlocks.Count, i, 1, BrulionBlockKind.HorizontalRule,
                    indentLevel, indentPrefix, trimmed, trimmed, 0, false,
                    trimmed, line, false, false,
                    [new BrulionInlineSpan(BrulionInlineSpanKind.Text, trimmed, trimmed, string.Empty)]));
                i++;
                continue;
            }

            // Heading (`# ` .. `###### `)
            if (TryParseHeading(trimmed, out int headingLevel, out string headingPrefix, out string headingContent))
            {
                rawBlocks.Add(new BrulionBlockNode(
                    id, rawBlocks.Count, i, 1, BrulionBlockKind.Heading,
                    indentLevel, indentPrefix, headingPrefix, $"H{headingLevel}", headingLevel, false,
                    headingContent, line, collapsed, false,
                    ParseInlineSpans(headingContent)));
                i++;
                continue;
            }

            // Task item (`- [ ] `, `- [x] `, `* [X] `, `+ [ ] `)
            if (TryParseTask(trimmed, out string bulletMarker, out bool isChecked, out string taskPrefix, out string taskContent))
            {
                rawBlocks.Add(new BrulionBlockNode(
                    id, rawBlocks.Count, i, 1, BrulionBlockKind.Task,
                    indentLevel, indentPrefix, taskPrefix, bulletMarker, 0, isChecked,
                    taskContent, line, collapsed, false,
                    ParseInlineSpans(taskContent)));
                i++;
                continue;
            }

            // Bullet list item (`- `, `* `, `+ `)
            if (TryParseBullet(trimmed, out string bMarker, out string bPrefix, out string bContent))
            {
                rawBlocks.Add(new BrulionBlockNode(
                    id, rawBlocks.Count, i, 1, BrulionBlockKind.Bullet,
                    indentLevel, indentPrefix, bPrefix, bMarker, 0, false,
                    bContent, line, collapsed, false,
                    ParseInlineSpans(bContent)));
                i++;
                continue;
            }

            // Ordered list item (`1. `, `2) `)
            if (TryParseOrdered(trimmed, out string oMarker, out string oPrefix, out string oContent))
            {
                rawBlocks.Add(new BrulionBlockNode(
                    id, rawBlocks.Count, i, 1, BrulionBlockKind.Ordered,
                    indentLevel, indentPrefix, oPrefix, oMarker, 0, false,
                    oContent, line, collapsed, false,
                    ParseInlineSpans(oContent)));
                i++;
                continue;
            }

            // Callout (`> [!TYPE] title` + optional continuation `> ` lines)
            if (TryParseCallout(trimmed, out string calloutMarker, out string calloutPrefix, out string calloutTitle))
            {
                int endIdx = i;
                for (int j = i + 1; j < lines.Length; j++)
                {
                    (_, _, string nextTrimmed) = SplitIndent(lines[j]);
                    if (nextTrimmed.StartsWith('>'))
                    {
                        endIdx = j;
                    }
                    else
                    {
                        break;
                    }
                }
                int count = endIdx - i + 1;
                string raw = string.Join(lineEnding, lines[i..(endIdx + 1)]);
                string display = count == 1 ? calloutTitle : raw;
                rawBlocks.Add(new BrulionBlockNode(
                    id, rawBlocks.Count, i, count, BrulionBlockKind.Callout,
                    indentLevel, indentPrefix, calloutPrefix, calloutMarker, 0, false,
                    display, raw, collapsed, false,
                    ParseInlineSpans(display)));
                i = endIdx + 1;
                continue;
            }

            // Blockquote (`> `)
            if (TryParseQuote(trimmed, out string qPrefix, out string qContent))
            {
                rawBlocks.Add(new BrulionBlockNode(
                    id, rawBlocks.Count, i, 1, BrulionBlockKind.Quote,
                    indentLevel, indentPrefix, qPrefix, ">", 0, false,
                    qContent, line, collapsed, false,
                    ParseInlineSpans(qContent)));
                i++;
                continue;
            }

            // Pipe table (2+ consecutive lines containing `|`, or line starting/ending with `|` followed by separator)
            if (LooksLikeTableRow(trimmed) && i + 1 < lines.Length && LooksLikeTableSeparator(SplitIndent(lines[i + 1]).Trimmed))
            {
                int endIdx = i + 1;
                for (int j = i + 2; j < lines.Length; j++)
                {
                    (_, _, string nextTrimmed) = SplitIndent(lines[j]);
                    if (string.IsNullOrWhiteSpace(nextTrimmed) || !LooksLikeTableRow(nextTrimmed))
                    {
                        break;
                    }
                    endIdx = j;
                }
                int count = endIdx - i + 1;
                string raw = string.Join(lineEnding, lines[i..(endIdx + 1)]);
                rawBlocks.Add(new BrulionBlockNode(
                    id, rawBlocks.Count, i, count, BrulionBlockKind.Table,
                    indentLevel, indentPrefix, string.Empty, "table", 0, false,
                    raw, raw, collapsed, false,
                    ParseInlineSpans(raw)));
                i = endIdx + 1;
                continue;
            }

            // Plain paragraph line
            rawBlocks.Add(new BrulionBlockNode(
                id, rawBlocks.Count, i, 1, BrulionBlockKind.Paragraph,
                indentLevel, indentPrefix, string.Empty, string.Empty, 0, false,
                trimmed, line, false, false,
                ParseInlineSpans(trimmed)));
            i++;
        }

        // Compute HasChildren for headings and outline items.
        var finalized = new List<BrulionBlockNode>(rawBlocks.Count);
        for (int idx = 0; idx < rawBlocks.Count; idx++)
        {
            BrulionBlockNode node = rawBlocks[idx];
            bool hasChildren = ComputeHasChildren(rawBlocks, idx);
            finalized.Add(hasChildren == node.HasChildren ? node : node with { HasChildren = hasChildren });
        }

        return new BrulionParsedDocument(lineEnding, endsWithNewline, finalized);
    }

    public static string Serialize(BrulionParsedDocument doc)
    {
        if (doc.Blocks.Count == 0)
        {
            return string.Empty;
        }
        var sb = new StringBuilder();
        for (int i = 0; i < doc.Blocks.Count; i++)
        {
            if (i > 0)
            {
                sb.Append(doc.LineEnding);
            }
            sb.Append(doc.Blocks[i].RawBlock);
        }
        if (doc.EndsWithNewline)
        {
            sb.Append(doc.LineEnding);
        }
        return sb.ToString();
    }

    public static bool IsBlockHiddenByFold(IReadOnlyList<BrulionBlockNode> blocks, int index)
    {
        if (index <= 0 || index >= blocks.Count)
        {
            return false;
        }
        BrulionBlockNode target = blocks[index];
        int targetIndent = target.IndentLevel;
        int targetHeading = target.Kind == BrulionBlockKind.Heading ? target.HeadingLevel : int.MaxValue;

        // Check enclosing collapsed heading
        for (int i = index - 1; i >= 0; i--)
        {
            BrulionBlockNode prev = blocks[i];
            if (prev.Kind == BrulionBlockKind.Heading && prev.HeadingLevel < targetHeading)
            {
                if (prev.IsCollapsed)
                {
                    return true;
                }
                targetHeading = prev.HeadingLevel;
            }
        }

        // Check enclosing collapsed outline item (bullet / ordered / task)
        if (target.Kind is not BrulionBlockKind.Heading and not BrulionBlockKind.Frontmatter)
        {
            int curIndent = targetIndent;
            for (int i = index - 1; i >= 0; i--)
            {
                BrulionBlockNode prev = blocks[i];
                if (prev.Kind == BrulionBlockKind.Blank)
                {
                    continue;
                }
                if (prev.Kind == BrulionBlockKind.Heading || prev.Kind == BrulionBlockKind.Frontmatter)
                {
                    break;
                }
                if (prev.IndentLevel < curIndent)
                {
                    if (prev.Kind is BrulionBlockKind.Bullet or BrulionBlockKind.Ordered or BrulionBlockKind.Task && prev.IsCollapsed)
                    {
                        return true;
                    }
                    curIndent = prev.IndentLevel;
                    if (curIndent == 0)
                    {
                        break;
                    }
                }
            }
        }

        return false;
    }

    public static IReadOnlyList<BrulionInlineSpan> ParseInlineSpans(string? text)
    {
        if (string.IsNullOrEmpty(text))
        {
            return [];
        }

        var spans = new List<BrulionInlineSpan>();
        var plain = new StringBuilder();

        void FlushPlain()
        {
            if (plain.Length > 0)
            {
                string s = plain.ToString();
                spans.Add(new BrulionInlineSpan(BrulionInlineSpanKind.Text, s, s, string.Empty));
                plain.Clear();
            }
        }

        int i = 0;
        int len = text.Length;
        while (i < len)
        {
            char c = text[i];

            // Inline code: `...` (must have closing backtick)
            if (c == '`')
            {
                int tickCount = 1;
                while (i + tickCount < len && text[i + tickCount] == '`')
                {
                    tickCount++;
                }
                string fence = text.Substring(i, tickCount);
                int close = text.IndexOf(fence, i + tickCount, StringComparison.Ordinal);
                if (close > i + tickCount)
                {
                    FlushPlain();
                    string raw = text[i..(close + tickCount)];
                    string inner = text[(i + tickCount)..close];
                    spans.Add(new BrulionInlineSpan(BrulionInlineSpanKind.Code, raw, inner, string.Empty));
                    i = close + tickCount;
                    continue;
                }
                plain.Append(fence);
                i += tickCount;
                continue;
            }

            // Wikilink: [[target]] or [[target|alias]]
            if (c == '[' && i + 1 < len && text[i + 1] == '[')
            {
                int close = text.IndexOf("]]", i + 2, StringComparison.Ordinal);
                if (close > i + 2)
                {
                    string inner = text[(i + 2)..close];
                    if (!inner.Contains('\n') && !inner.Contains('\r'))
                    {
                        FlushPlain();
                        string raw = text[i..(close + 2)];
                        int pipe = inner.IndexOf('|');
                        string target = pipe >= 0 ? inner[..pipe].Trim() : inner.Trim();
                        string display = pipe >= 0 ? inner[(pipe + 1)..].Trim() : target;
                        if (string.IsNullOrEmpty(display))
                        {
                            display = target;
                        }
                        if (!string.IsNullOrEmpty(target))
                        {
                            spans.Add(new BrulionInlineSpan(BrulionInlineSpanKind.Wikilink, raw, display, target));
                            i = close + 2;
                            continue;
                        }
                    }
                }
            }

            // Block ref embed: ((block-id))
            if (c == '(' && i + 1 < len && text[i + 1] == '(')
            {
                int close = text.IndexOf("))", i + 2, StringComparison.Ordinal);
                if (close > i + 2)
                {
                    string inner = text[(i + 2)..close].Trim();
                    if (!string.IsNullOrEmpty(inner) && !inner.Contains('\n') && !inner.Contains(' '))
                    {
                        FlushPlain();
                        string raw = text[i..(close + 2)];
                        spans.Add(new BrulionInlineSpan(BrulionInlineSpanKind.BlockRef, raw, inner, inner));
                        i = close + 2;
                        continue;
                    }
                }
            }

            // Markdown link: [label](url)
            if (c == '[')
            {
                int mid = text.IndexOf("](", i + 1, StringComparison.Ordinal);
                if (mid > i + 1)
                {
                    int close = text.IndexOf(')', mid + 2);
                    if (close > mid + 2)
                    {
                        string label = text[(i + 1)..mid];
                        string url = text[(mid + 2)..close].Trim();
                        if (!label.Contains('\n') && !url.Contains('\n') && !string.IsNullOrEmpty(url))
                        {
                            FlushPlain();
                            string raw = text[i..(close + 1)];
                            spans.Add(new BrulionInlineSpan(BrulionInlineSpanKind.Link, raw, label, url));
                            i = close + 1;
                            continue;
                        }
                    }
                }
            }

            // Bold: **...** or __...__
            if ((c == '*' || c == '_') && i + 1 < len && text[i + 1] == c)
            {
                string delim = c == '*' ? "**" : "__";
                int close = text.IndexOf(delim, i + 2, StringComparison.Ordinal);
                if (close > i + 2 && !string.IsNullOrWhiteSpace(text[(i + 2)..close]))
                {
                    FlushPlain();
                    string raw = text[i..(close + 2)];
                    string inner = text[(i + 2)..close];
                    spans.Add(new BrulionInlineSpan(BrulionInlineSpanKind.Bold, raw, inner, string.Empty));
                    i = close + 2;
                    continue;
                }
                plain.Append(delim);
                i += 2;
                continue;
            }

            // Italic: *...* or _..._
            if (c == '*' || (c == '_' && (i == 0 || !char.IsLetterOrDigit(text[i - 1]))))
            {
                int close = FindClosingSingleDelimiter(text, i + 1, c);
                if (close > i + 1)
                {
                    string inner = text[(i + 1)..close];
                    if (!char.IsWhiteSpace(inner[0]) && !char.IsWhiteSpace(inner[^1]))
                    {
                        FlushPlain();
                        string raw = text[i..(close + 1)];
                        spans.Add(new BrulionInlineSpan(BrulionInlineSpanKind.Italic, raw, inner, string.Empty));
                        i = close + 1;
                        continue;
                    }
                }
            }

            // Tag: #tag (must start at beginning or after whitespace/opening punct, not inside words or HTML entities)
            if (c == '#' && (i == 0 || char.IsWhiteSpace(text[i - 1]) || text[i - 1] is '(' or '[' or ',' or ';'))
            {
                int end = i + 1;
                while (end < len && IsTagChar(text[end]))
                {
                    end++;
                }
                if (end > i + 1)
                {
                    string tagBody = text[(i + 1)..end];
                    // Reject pure punctuation like "#/" or "#-"
                    if (tagBody.Any(char.IsLetter))
                    {
                        FlushPlain();
                        string raw = text[i..end];
                        spans.Add(new BrulionInlineSpan(BrulionInlineSpanKind.Tag, raw, raw, tagBody));
                        i = end;
                        continue;
                    }
                }
            }

            // Obsidian trailing block reference: ^block-id (at start or after whitespace)
            if (c == '^' && (i == 0 || char.IsWhiteSpace(text[i - 1])))
            {
                int end = i + 1;
                while (end < len && (char.IsLetterOrDigit(text[end]) || text[end] is '-' or '_'))
                {
                    end++;
                }
                if (end > i + 1 && (end == len || char.IsWhiteSpace(text[end])))
                {
                    FlushPlain();
                    string raw = text[i..end];
                    string refId = text[(i + 1)..end];
                    spans.Add(new BrulionInlineSpan(BrulionInlineSpanKind.BlockRef, raw, raw, refId));
                    i = end;
                    continue;
                }
            }

            plain.Append(c);
            i++;
        }

        FlushPlain();
        return spans;
    }

    public static string ToggleTask(string markdown, int blockIndex)
    {
        BrulionParsedDocument doc = Parse(markdown);
        if (blockIndex < 0 || blockIndex >= doc.Blocks.Count)
        {
            return markdown;
        }
        BrulionBlockNode node = doc.Blocks[blockIndex];
        if (node.Kind != BrulionBlockKind.Task)
        {
            return markdown;
        }
        bool nextChecked = !node.IsChecked;
        string nextPrefix = $"{node.Marker} [{(nextChecked ? 'x' : ' ')}] ";
        string nextRaw = $"{node.IndentPrefix}{nextPrefix}{node.Content}";
        var blocks = doc.Blocks.ToList();
        blocks[blockIndex] = node with
        {
            IsChecked = nextChecked,
            Prefix = nextPrefix,
            RawBlock = nextRaw,
        };
        return Serialize(doc with { Blocks = blocks });
    }

    public static string IndentBlock(string markdown, int blockIndex)
    {
        BrulionParsedDocument doc = Parse(markdown);
        if (blockIndex < 0 || blockIndex >= doc.Blocks.Count)
        {
            return markdown;
        }
        BrulionBlockNode node = doc.Blocks[blockIndex];
        if (node.Kind is BrulionBlockKind.Frontmatter or BrulionBlockKind.Blank)
        {
            return markdown;
        }
        string nextIndent = node.IndentPrefix + DefaultIndentUnit;
        string nextRaw = ApplyIndentToRawBlock(node.RawBlock, nextIndent, doc.LineEnding, addUnit: DefaultIndentUnit);
        var blocks = doc.Blocks.ToList();
        blocks[blockIndex] = node with
        {
            IndentPrefix = nextIndent,
            IndentLevel = node.IndentLevel + 1,
            RawBlock = nextRaw,
        };
        return Serialize(doc with { Blocks = blocks });
    }

    public static string OutdentBlock(string markdown, int blockIndex)
    {
        BrulionParsedDocument doc = Parse(markdown);
        if (blockIndex < 0 || blockIndex >= doc.Blocks.Count)
        {
            return markdown;
        }
        BrulionBlockNode node = doc.Blocks[blockIndex];
        if (node.Kind is BrulionBlockKind.Frontmatter or BrulionBlockKind.Blank || node.IndentPrefix.Length == 0)
        {
            return markdown;
        }
        int removeCount = node.IndentPrefix.StartsWith('\t')
            ? 1
            : node.IndentPrefix.StartsWith("  ", StringComparison.Ordinal)
                ? 2
                : 1;
        string nextIndent = node.IndentPrefix[removeCount..];
        string nextRaw = RemoveIndentFromRawBlock(node.RawBlock, removeCount, doc.LineEnding);
        var blocks = doc.Blocks.ToList();
        blocks[blockIndex] = node with
        {
            IndentPrefix = nextIndent,
            IndentLevel = Math.Max(0, node.IndentLevel - 1),
            RawBlock = nextRaw,
        };
        return Serialize(doc with { Blocks = blocks });
    }

    public static string MoveBlockUp(string markdown, int blockIndex)
    {
        BrulionParsedDocument doc = Parse(markdown);
        if (blockIndex <= 0 || blockIndex >= doc.Blocks.Count)
        {
            return markdown;
        }
        // Keep frontmatter anchored at index 0.
        if (doc.Blocks[blockIndex].Kind == BrulionBlockKind.Frontmatter
            || doc.Blocks[blockIndex - 1].Kind == BrulionBlockKind.Frontmatter)
        {
            return markdown;
        }
        var blocks = doc.Blocks.ToList();
        (blocks[blockIndex - 1], blocks[blockIndex]) = (blocks[blockIndex], blocks[blockIndex - 1]);
        return Serialize(doc with { Blocks = blocks });
    }

    public static string MoveBlockDown(string markdown, int blockIndex)
    {
        BrulionParsedDocument doc = Parse(markdown);
        if (blockIndex < 0 || blockIndex >= doc.Blocks.Count - 1)
        {
            return markdown;
        }
        if (doc.Blocks[blockIndex].Kind == BrulionBlockKind.Frontmatter)
        {
            return markdown;
        }
        var blocks = doc.Blocks.ToList();
        (blocks[blockIndex], blocks[blockIndex + 1]) = (blocks[blockIndex + 1], blocks[blockIndex]);
        return Serialize(doc with { Blocks = blocks });
    }

    public static string UpdateBlockContent(string markdown, int blockIndex, string newContent)
    {
        BrulionParsedDocument doc = Parse(markdown);
        if (blockIndex < 0 || blockIndex >= doc.Blocks.Count)
        {
            return markdown;
        }
        BrulionBlockNode node = doc.Blocks[blockIndex];
        string sanitized = (newContent ?? string.Empty).Replace("\r", string.Empty).Replace("\n", " ");
        string nextRaw;
        if (!node.IsEditableSingleLine)
        {
            nextRaw = newContent ?? string.Empty;
        }
        else if (node.Kind == BrulionBlockKind.Callout)
        {
            string rest = string.Empty;
            int nl = node.RawBlock.IndexOf(doc.LineEnding, StringComparison.Ordinal);
            if (nl >= 0)
            {
                rest = node.RawBlock[nl..];
            }
            nextRaw = $"{node.IndentPrefix}{node.Prefix}{sanitized}{rest}";
        }
        else
        {
            nextRaw = $"{node.IndentPrefix}{node.Prefix}{sanitized}";
        }

        var blocks = doc.Blocks.ToList();
        blocks[blockIndex] = node with
        {
            Content = sanitized,
            RawBlock = nextRaw,
            InlineSpans = ParseInlineSpans(sanitized),
        };
        return Serialize(doc with { Blocks = blocks });
    }

    public static string InsertBlockAfter(
        string markdown,
        int blockIndex,
        string text = "",
        BrulionBlockKind kind = BrulionBlockKind.Bullet)
    {
        BrulionParsedDocument doc = Parse(markdown);
        string lineEnding = string.IsNullOrEmpty(doc.LineEnding) ? "\n" : doc.LineEnding;
        string cleanText = (text ?? string.Empty).Replace("\r", string.Empty).Replace("\n", " ");

        if (doc.Blocks.Count == 0)
        {
            string firstPrefix = kind switch
            {
                BrulionBlockKind.Task => "- [ ] ",
                BrulionBlockKind.Bullet => "- ",
                BrulionBlockKind.Ordered => "1. ",
                BrulionBlockKind.Heading => "# ",
                BrulionBlockKind.Quote => "> ",
                _ => string.Empty,
            };
            return firstPrefix + cleanText;
        }

        int insertAt = Math.Clamp(blockIndex + 1, 0, doc.Blocks.Count);
        BrulionBlockNode? anchor = blockIndex >= 0 && blockIndex < doc.Blocks.Count
            ? doc.Blocks[blockIndex]
            : null;
        string indent = anchor is not null && anchor.Kind is not BrulionBlockKind.Frontmatter and not BrulionBlockKind.Heading
            ? anchor.IndentPrefix
            : string.Empty;
        string prefix = kind switch
        {
            BrulionBlockKind.Task => "- [ ] ",
            BrulionBlockKind.Bullet => "- ",
            BrulionBlockKind.Ordered => "1. ",
            BrulionBlockKind.Heading => "## ",
            BrulionBlockKind.Quote => "> ",
            _ => string.Empty,
        };
        string raw = $"{indent}{prefix}{cleanText}";
        var newBlock = new BrulionBlockNode(
            Id: $"b-new-{insertAt}",
            Index: insertAt,
            LineIndex: 0,
            LineCount: 1,
            Kind: kind,
            IndentLevel: ComputeIndentLevel(indent),
            IndentPrefix: indent,
            Prefix: prefix,
            Marker: prefix.Trim(),
            HeadingLevel: kind == BrulionBlockKind.Heading ? 2 : 0,
            IsChecked: false,
            Content: cleanText,
            RawBlock: raw,
            IsCollapsed: false,
            HasChildren: false,
            InlineSpans: ParseInlineSpans(cleanText));

        var blocks = doc.Blocks.ToList();
        blocks.Insert(insertAt, newBlock);
        return Serialize(doc with { Blocks = blocks, LineEnding = lineEnding });
    }

    public static string DeleteBlock(string markdown, int blockIndex)
    {
        BrulionParsedDocument doc = Parse(markdown);
        if (blockIndex < 0 || blockIndex >= doc.Blocks.Count)
        {
            return markdown;
        }
        var blocks = doc.Blocks.ToList();
        blocks.RemoveAt(blockIndex);
        if (blocks.Count == 0)
        {
            return string.Empty;
        }
        return Serialize(doc with { Blocks = blocks });
    }

    private static string DetectLineEnding(string text)
    {
        int crlf = text.IndexOf("\r\n", StringComparison.Ordinal);
        return crlf >= 0 ? "\r\n" : "\n";
    }

    private static string[] SplitLines(string text, out string lineEnding)
    {
        lineEnding = DetectLineEnding(text);
        string normalized = text.Replace("\r\n", "\n").Replace('\r', '\n');
        bool trailing = normalized.EndsWith('\n');
        string withoutTrailing = trailing ? normalized[..^1] : normalized;
        return withoutTrailing.Split('\n');
    }

    private static (string IndentPrefix, int IndentLevel, string Trimmed) SplitIndent(string line)
    {
        int idx = 0;
        while (idx < line.Length && (line[idx] == ' ' || line[idx] == '\t'))
        {
            idx++;
        }
        string indent = line[..idx];
        return (indent, ComputeIndentLevel(indent), line[idx..]);
    }

    private static int ComputeIndentLevel(string indent)
    {
        int spaces = 0;
        foreach (char ch in indent)
        {
            spaces += ch == '\t' ? 2 : 1;
        }
        return spaces / 2;
    }

    private static bool IsFrontmatterFence(string line) =>
        string.Equals(line.TrimEnd(), "---", StringComparison.Ordinal);

    private static bool IsHorizontalRule(string trimmed)
    {
        if (trimmed.Length < 3)
        {
            return false;
        }
        char marker = trimmed[0];
        if (marker is not ('-' or '*' or '_'))
        {
            return false;
        }
        int count = 0;
        foreach (char ch in trimmed)
        {
            if (ch == marker)
            {
                count++;
            }
            else if (!char.IsWhiteSpace(ch))
            {
                return false;
            }
        }
        return count >= 3;
    }

    private static bool TryParseCodeFenceOpen(string trimmed, out char fenceChar, out int fenceLen, out string info)
    {
        fenceChar = '\0';
        fenceLen = 0;
        info = string.Empty;
        if (trimmed.Length < 3 || (trimmed[0] != '`' && trimmed[0] != '~'))
        {
            return false;
        }
        fenceChar = trimmed[0];
        int i = 0;
        while (i < trimmed.Length && trimmed[i] == fenceChar)
        {
            i++;
        }
        if (i < 3)
        {
            return false;
        }
        fenceLen = i;
        info = trimmed[i..].Trim();
        return true;
    }

    private static bool IsCodeFenceClose(string trimmed, char fenceChar, int minLen)
    {
        if (trimmed.Length < minLen)
        {
            return false;
        }
        int i = 0;
        while (i < trimmed.Length && trimmed[i] == fenceChar)
        {
            i++;
        }
        return i >= minLen && string.IsNullOrWhiteSpace(trimmed[i..]);
    }

    private static bool TryParseHeading(string trimmed, out int level, out string prefix, out string content)
    {
        level = 0;
        prefix = string.Empty;
        content = string.Empty;
        int i = 0;
        while (i < trimmed.Length && i < 6 && trimmed[i] == '#')
        {
            i++;
        }
        if (i == 0 || i >= trimmed.Length || trimmed[i] != ' ')
        {
            return false;
        }
        level = i;
        prefix = trimmed[..(i + 1)];
        content = trimmed[(i + 1)..];
        return true;
    }

    private static bool TryParseTask(string trimmed, out string marker, out bool isChecked, out string prefix, out string content)
    {
        marker = string.Empty;
        isChecked = false;
        prefix = string.Empty;
        content = string.Empty;
        if (trimmed.Length >= 5
            && trimmed[0] is '-' or '*' or '+'
            && trimmed[1] == ' '
            && trimmed[2] == '['
            && trimmed[3] is ' ' or 'x' or 'X'
            && trimmed[4] == ']'
            && (trimmed.Length == 5 || trimmed[5] == ' '))
        {
            marker = trimmed[0].ToString();
            isChecked = trimmed[3] is 'x' or 'X';
            int contentStart = trimmed.Length >= 6 ? 6 : 5;
            prefix = trimmed[..contentStart];
            content = trimmed[contentStart..];
            return true;
        }
        return false;
    }

    private static bool TryParseBullet(string trimmed, out string marker, out string prefix, out string content)
    {
        marker = string.Empty;
        prefix = string.Empty;
        content = string.Empty;
        if (trimmed.Length >= 2 && trimmed[0] is '-' or '*' or '+' && trimmed[1] == ' ')
        {
            marker = trimmed[0].ToString();
            prefix = trimmed[..2];
            content = trimmed[2..];
            return true;
        }
        return false;
    }

    private static bool TryParseOrdered(string trimmed, out string marker, out string prefix, out string content)
    {
        marker = string.Empty;
        prefix = string.Empty;
        content = string.Empty;
        int i = 0;
        while (i < trimmed.Length && char.IsDigit(trimmed[i]))
        {
            i++;
        }
        if (i == 0 || i + 1 >= trimmed.Length || trimmed[i] is not ('.' or ')') || trimmed[i + 1] != ' ')
        {
            return false;
        }
        marker = trimmed[..(i + 1)];
        prefix = trimmed[..(i + 2)];
        content = trimmed[(i + 2)..];
        return true;
    }

    private static bool TryParseCallout(string trimmed, out string marker, out string prefix, out string title)
    {
        marker = string.Empty;
        prefix = string.Empty;
        title = string.Empty;
        if (!trimmed.StartsWith('>') )
        {
            return false;
        }
        int afterGt = trimmed.Length > 1 && trimmed[1] == ' ' ? 2 : 1;
        string rest = trimmed[afterGt..];
        if (!rest.StartsWith("[!", StringComparison.Ordinal))
        {
            return false;
        }
        int close = rest.IndexOf(']');
        if (close <= 2)
        {
            return false;
        }
        marker = rest[..(close + 1)];
        int afterMarker = close + 1;
        if (afterMarker < rest.Length && rest[afterMarker] is '+' or '-')
        {
            marker += rest[afterMarker];
            afterMarker++;
        }
        if (afterMarker < rest.Length && rest[afterMarker] == ' ')
        {
            afterMarker++;
        }
        prefix = trimmed[..(afterGt + afterMarker)];
        title = rest[afterMarker..];
        return true;
    }

    private static bool TryParseQuote(string trimmed, out string prefix, out string content)
    {
        prefix = string.Empty;
        content = string.Empty;
        if (trimmed.StartsWith('>'))
        {
            int afterGt = trimmed.Length > 1 && trimmed[1] == ' ' ? 2 : 1;
            prefix = trimmed[..afterGt];
            content = trimmed[afterGt..];
            return true;
        }
        return false;
    }

    private static bool LooksLikeTableRow(string trimmed) => trimmed.Contains('|');

    private static bool LooksLikeTableSeparator(string trimmed)
    {
        if (!trimmed.Contains('|') || !trimmed.Contains('-'))
        {
            return false;
        }
        foreach (char ch in trimmed)
        {
            if (ch is not ('|' or '-' or ':' or ' ' or '\t'))
            {
                return false;
            }
        }
        return true;
    }

    private static bool ComputeHasChildren(IReadOnlyList<BrulionBlockNode> blocks, int idx)
    {
        BrulionBlockNode node = blocks[idx];
        if (node.Kind == BrulionBlockKind.Heading)
        {
            for (int j = idx + 1; j < blocks.Count; j++)
            {
                if (blocks[j].Kind == BrulionBlockKind.Blank)
                {
                    continue;
                }
                if (blocks[j].Kind == BrulionBlockKind.Heading && blocks[j].HeadingLevel <= node.HeadingLevel)
                {
                    return false;
                }
                return true;
            }
            return false;
        }

        if (node.Kind is BrulionBlockKind.Bullet or BrulionBlockKind.Ordered or BrulionBlockKind.Task)
        {
            for (int j = idx + 1; j < blocks.Count; j++)
            {
                if (blocks[j].Kind == BrulionBlockKind.Blank)
                {
                    continue;
                }
                if (blocks[j].Kind is BrulionBlockKind.Heading or BrulionBlockKind.Frontmatter)
                {
                    return false;
                }
                return blocks[j].IndentLevel > node.IndentLevel;
            }
        }

        return false;
    }

    private static int FindClosingSingleDelimiter(string text, int startIndex, char delimiter)
    {
        for (int i = startIndex; i < text.Length; i++)
        {
            if (text[i] == delimiter)
            {
                // Avoid matching part of a double delimiter like `**`
                if (i + 1 < text.Length && text[i + 1] == delimiter)
                {
                    i++;
                    continue;
                }
                return i;
            }
        }
        return -1;
    }

    private static bool IsTagChar(char ch) =>
        char.IsLetterOrDigit(ch) || ch is '_' or '-' or '/';

    private static string ApplyIndentToRawBlock(string raw, string _, string lineEnding, string addUnit)
    {
        string[] parts = raw.Split(lineEnding);
        for (int i = 0; i < parts.Length; i++)
        {
            parts[i] = addUnit + parts[i];
        }
        return string.Join(lineEnding, parts);
    }

    private static string RemoveIndentFromRawBlock(string raw, int removeCount, string lineEnding)
    {
        string[] parts = raw.Split(lineEnding);
        for (int i = 0; i < parts.Length; i++)
        {
            int stripped = 0;
            while (stripped < removeCount && stripped < parts[i].Length && (parts[i][stripped] == ' ' || parts[i][stripped] == '\t'))
            {
                stripped++;
            }
            parts[i] = parts[i][stripped..];
        }
        return string.Join(lineEnding, parts);
    }
}
