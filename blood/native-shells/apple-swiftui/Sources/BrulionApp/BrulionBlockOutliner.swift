import Foundation
import SwiftUI

#if os(macOS)
import AppKit
#elseif os(iOS)
import UIKit
#endif

// MARK: - Block Outliner & Inline Markdown Models

/// Structured Markdown block kind recognized by the Apple SwiftUI interactive outliner.
public enum BrulionBlockKind: String, CaseIterable, Sendable, Equatable {
    case paragraph
    case heading
    case bullet
    case ordered
    case task
    case quote
    case callout
    case codeFence
    case table
    case math
    case frontmatter
    case horizontalRule
    case blank
}

/// Inline Markdown span kind recognized inside a single block node.
public enum BrulionInlineSpanKind: String, CaseIterable, Sendable, Equatable {
    case text
    case bold
    case italic
    case code
    case wikilink
    case tag
    case link
    case blockRef
}

/// One parsed inline Markdown span preserving raw syntax, display label, and link target.
public struct BrulionInlineSpan: Identifiable, Sendable, Equatable {
    public let id: String
    public let kind: BrulionInlineSpanKind
    public let rawText: String
    public let displayText: String
    public let target: String
    public let isSafeUrl: Bool

    public init(
        id: String,
        kind: BrulionInlineSpanKind,
        rawText: String,
        displayText: String,
        target: String = "",
        isSafeUrl: Bool = true
    ) {
        self.id = id
        self.kind = kind
        self.rawText = rawText
        self.displayText = displayText
        self.target = target
        self.isSafeUrl = isSafeUrl
    }

    public var isClickable: Bool {
        switch kind {
        case .wikilink, .tag, .blockRef:
            return true
        case .link:
            return isSafeUrl
        case .text, .bold, .italic, .code:
            return false
        }
    }

    public var chipLabel: String {
        switch kind {
        case .wikilink:
            return "[[\(displayText)]]"
        case .tag:
            return target.hasPrefix("#") ? target : "#\(target)"
        case .link:
            return displayText
        case .blockRef:
            return rawText
        case .text, .bold, .italic, .code:
            return displayText
        }
    }
}

/// One parsed Markdown block node with lossless round-trip metadata.
public struct BrulionBlockNode: Identifiable, Sendable, Equatable {
    public let id: String
    public let index: Int
    public let lineIndex: Int
    public let lineCount: Int
    public let kind: BrulionBlockKind
    public let indentLevel: Int
    public let indentPrefix: String
    public let prefix: String
    public let marker: String
    public let headingLevel: Int
    public let isChecked: Bool
    public let content: String
    public let rawBlock: String
    public let isCollapsed: Bool
    public let hasChildren: Bool
    public let inlineSpans: [BrulionInlineSpan]

    public var isTask: Bool {
        kind == .task
    }

    public var isFoldable: Bool {
        if hasChildren {
            return true
        }
        switch kind {
        case .codeFence, .frontmatter, .table, .math, .callout:
            return true
        case .paragraph, .heading, .bullet, .ordered, .task, .quote, .horizontalRule, .blank:
            return false
        }
    }

    public var isEditableSingleLine: Bool {
        switch kind {
        case .codeFence, .frontmatter, .table, .math, .horizontalRule, .blank:
            return false
        case .paragraph, .heading, .bullet, .ordered, .task, .quote, .callout:
            return true
        }
    }

    public var indentPoints: CGFloat {
        CGFloat(indentLevel) * 18.0
    }

    public var foldGlyph: String {
        guard isFoldable else { return "" }
        return isCollapsed ? "▸" : "▾"
    }

    public var kindGlyph: String {
        switch kind {
        case .heading:
            return "H\(min(max(headingLevel, 1), 6))"
        case .bullet:
            return "•"
        case .ordered:
            return marker.isEmpty ? "1." : marker
        case .task:
            return isChecked ? "☑" : "☐"
        case .quote:
            return "│"
        case .callout:
            return "!"
        case .codeFence:
            return "<>"
        case .table:
            return "▦"
        case .math:
            return "∑"
        case .frontmatter:
            return "---"
        case .horizontalRule:
            return "―"
        case .blank:
            return ""
        case .paragraph:
            return "¶"
        }
    }

    public var displayText: String {
        switch kind {
        case .blank:
            return ""
        case .horizontalRule:
            return "────────"
        case .frontmatter:
            return isCollapsed ? "YAML frontmatter…" : content
        case .codeFence:
            if isCollapsed {
                return marker.isEmpty ? "Code block…" : "Code (\(marker))…"
            }
            return content
        case .table:
            return isCollapsed ? "Table…" : content
        case .math:
            return isCollapsed ? "Math block…" : content
        case .paragraph, .heading, .bullet, .ordered, .task, .quote, .callout:
            return content
        }
    }

    public var accessibilityIdentifier: String {
        "outliner.block.\(index)"
    }
}

/// Losslessly parsed Markdown document preserving line-ending style and trailing newline state.
public struct BrulionParsedDocument: Sendable, Equatable {
    public let lineEnding: String
    public let endsWithNewline: Bool
    public let blocks: [BrulionBlockNode]

    public static let empty = BrulionParsedDocument(lineEnding: "\n", endsWithNewline: false, blocks: [])

    public init(lineEnding: String, endsWithNewline: Bool, blocks: [BrulionBlockNode]) {
        self.lineEnding = lineEnding
        self.endsWithNewline = endsWithNewline
        self.blocks = blocks
    }

    /// Returns the index of the first body block after any leading YAML frontmatter,
    /// or `0` if the document has no frontmatter or no body blocks.
    public var firstEditableBodyIndex: Int {
        if let first = blocks.first, first.kind == .frontmatter, blocks.count > 1 {
            return 1
        }
        return 0
    }
}

// MARK: - Vault-Jail & Safe URL Validators

/// Strict vault-jail relative path validator shared by wikilink navigation, Bases row creation,
/// and PDF rendering. Rejects traversal segments, absolute paths, drive letters, URL schemes,
/// null bytes, and ASCII control characters.
public enum BrulionVaultPathValidator {
    public static func normalizeRelativePath(_ raw: String) -> String? {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }
        if trimmed.contains("\0") { return nil }
        for scalar in trimmed.unicodeScalars where scalar.value < 0x20 || scalar.value == 0x7F {
            return nil
        }
        if trimmed.hasPrefix("/") || trimmed.hasPrefix("\\") {
            return nil
        }
        if trimmed.contains("://") {
            return nil
        }
        // Reject Windows drive-letter prefixes such as `C:\foo` or `C:foo`.
        let scalars = Array(trimmed.unicodeScalars)
        if scalars.count >= 2 && scalars[1] == ":" && isAsciiLetter(scalars[0]) {
            return nil
        }

        let unified = trimmed.replacingOccurrences(of: "\\", with: "/")
        let rawParts = unified.split(separator: "/", omittingEmptySubsequences: false)
        var cleanParts: [String] = []
        cleanParts.reserveCapacity(rawParts.count)
        for part in rawParts {
            let segment = String(part)
            if segment.isEmpty || segment == "." {
                continue
            }
            if segment == ".." {
                return nil
            }
            cleanParts.append(segment)
        }
        guard !cleanParts.isEmpty else { return nil }
        return cleanParts.joined(separator: "/")
    }

    /// Resolves a relative path inside `vaultRoot` using a strict trailing-separator prefix check
    /// so sibling directories like `/tmp/vault-evil` cannot bypass `/tmp/vault`.
    public static func resolveInsideVault(vaultRoot: String, relativePath: String) -> URL? {
        guard let normalized = normalizeRelativePath(relativePath) else { return nil }
        let rootTrimmed = vaultRoot.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !rootTrimmed.isEmpty else { return nil }

        let rootURL = URL(fileURLWithPath: rootTrimmed, isDirectory: true)
            .resolvingSymlinksInPath()
            .standardizedFileURL
        let rootPrefix = rootURL.path.hasSuffix("/") ? rootURL.path : rootURL.path + "/"

        var candidate = rootURL
        for segment in normalized.split(separator: "/") {
            candidate.appendPathComponent(String(segment))
        }
        let resolvedCandidate = candidate.resolvingSymlinksInPath().standardizedFileURL
        guard resolvedCandidate.path.hasPrefix(rootPrefix) else {
            return nil
        }
        return resolvedCandidate
    }

    private static func isAsciiLetter(_ scalar: UnicodeScalar) -> Bool {
        (scalar.value >= 0x41 && scalar.value <= 0x5A)
            || (scalar.value >= 0x61 && scalar.value <= 0x7A)
    }
}

/// Safe URL scheme validator for inline Markdown `[label](url)` links.
/// Rejects `javascript:`, `data:`, `vbscript:`, `file:`, and control characters.
public enum BrulionUrlSafety {
    public static func isSafeLinkUrl(_ raw: String) -> Bool {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return false }
        for scalar in trimmed.unicodeScalars where scalar.value < 0x20 || scalar.value == 0x7F {
            return false
        }
        if trimmed.hasPrefix("#") {
            return true
        }
        if trimmed.hasPrefix("//") {
            return false
        }
        let lower = trimmed.lowercased()
        let blockedPrefixes = ["javascript:", "data:", "vbscript:", "file:", "blob:"]
        if blockedPrefixes.contains(where: { lower.hasPrefix($0) }) {
            return false
        }
        guard let colonIdx = lower.firstIndex(of: ":") else {
            // Relative path link without a scheme (validated against traversal)
            return BrulionVaultPathValidator.normalizeRelativePath(trimmed) != nil
        }
        let scheme = String(lower[..<colonIdx])
        // Only treat `<scheme>:` as a scheme when it precedes any `/` or `?` or `#`.
        if scheme.contains("/") || scheme.contains("?") || scheme.contains("#") {
            return BrulionVaultPathValidator.normalizeRelativePath(trimmed) != nil
        }
        return scheme == "https" || scheme == "http" || scheme == "mailto"
    }
}

// MARK: - Lossless Block Parser, Inline Span Parser & Structural Mutations

/// Pure-Foundation lossless Markdown block parser, serializer, inline span parser, and
/// structural outliner editor preserving Polish UTF-8 diacritics (`ąćęłńóśźż`), LF/CRLF,
/// trailing newline state, and unclosed fences.
public enum BrulionBlockParser {
    private static let defaultIndentUnit = "  "

    public static func parse(
        _ markdown: String,
        collapsedIds: Set<String> = []
    ) -> BrulionParsedDocument {
        guard !markdown.isEmpty else {
            return .empty
        }

        let lineEnding = detectLineEnding(markdown)
        let endsWithNewline = markdown.utf8.last == 0x0A || markdown.utf8.last == 0x0D
        let lines = splitLines(markdown)

        var rawBlocks: [BrulionBlockNode] = []
        rawBlocks.reserveCapacity(lines.count)
        var i = 0

        // Leading YAML frontmatter block (`---` ... `---` or `...`)
        if !lines.isEmpty && isFrontmatterFence(lines[0]) {
            var endIdx = -1
            if lines.count > 1 {
                for j in 1..<lines.count {
                    let cand = lines[j].trimmingCharacters(in: CharacterSet.whitespaces)
                    if isFrontmatterFence(lines[j]) || cand == "..." {
                        endIdx = j
                        break
                    }
                }
            }
            if endIdx > 0 {
                let raw = lines[0...endIdx].joined(separator: lineEnding)
                let id = "b-\(rawBlocks.count)"
                rawBlocks.append(
                    BrulionBlockNode(
                        id: id,
                        index: rawBlocks.count,
                        lineIndex: 0,
                        lineCount: endIdx + 1,
                        kind: .frontmatter,
                        indentLevel: 0,
                        indentPrefix: "",
                        prefix: "---",
                        marker: "yaml",
                        headingLevel: 0,
                        isChecked: false,
                        content: raw,
                        rawBlock: raw,
                        isCollapsed: collapsedIds.contains(id),
                        hasChildren: false,
                        inlineSpans: [
                            BrulionInlineSpan(id: "\(id)-s0", kind: .text, rawText: raw, displayText: raw),
                        ]
                    )
                )
                i = endIdx + 1
            }
        }

        while i < lines.count {
            let line = lines[i]
            let id = "b-\(rawBlocks.count)"
            let collapsed = collapsedIds.contains(id)

            // Blank line
            if line.trimmingCharacters(in: .whitespaces).isEmpty {
                rawBlocks.append(
                    BrulionBlockNode(
                        id: id,
                        index: rawBlocks.count,
                        lineIndex: i,
                        lineCount: 1,
                        kind: .blank,
                        indentLevel: 0,
                        indentPrefix: "",
                        prefix: "",
                        marker: "",
                        headingLevel: 0,
                        isChecked: false,
                        content: "",
                        rawBlock: line,
                        isCollapsed: false,
                        hasChildren: false,
                        inlineSpans: []
                    )
                )
                i += 1
                continue
            }

            let (indentPrefix, indentLevel, trimmed) = splitIndent(line)

            // Fenced code block (``` or ~~~) — unclosed fences consume cleanly to EOF
            if let fence = parseCodeFenceOpen(trimmed) {
                var endIdx = i
                if i + 1 < lines.count {
                    for j in (i + 1)..<lines.count {
                        endIdx = j
                        let (_, _, candidate) = splitIndent(lines[j])
                        if isCodeFenceClose(candidate, char: fence.char, length: fence.length) {
                            break
                        }
                    }
                }
                let raw = lines[i...endIdx].joined(separator: lineEnding)
                rawBlocks.append(
                    BrulionBlockNode(
                        id: id,
                        index: rawBlocks.count,
                        lineIndex: i,
                        lineCount: endIdx - i + 1,
                        kind: .codeFence,
                        indentLevel: indentLevel,
                        indentPrefix: indentPrefix,
                        prefix: String(repeating: fence.char, count: fence.length),
                        marker: fence.info,
                        headingLevel: 0,
                        isChecked: false,
                        content: raw,
                        rawBlock: raw,
                        isCollapsed: collapsed,
                        hasChildren: false,
                        inlineSpans: [
                            BrulionInlineSpan(id: "\(id)-s0", kind: .code, rawText: raw, displayText: raw),
                        ]
                    )
                )
                i = endIdx + 1
                continue
            }

            // Math block ($$ ... $$) — unclosed math blocks consume cleanly to EOF
            if trimmed.hasPrefix("$$") {
                var endIdx = i
                let singleLine = trimmed.count > 4 && trimmed.hasSuffix("$$")
                if !singleLine && i + 1 < lines.count {
                    for j in (i + 1)..<lines.count {
                        endIdx = j
                        let (_, _, candidate) = splitIndent(lines[j])
                        if candidate.hasPrefix("$$") {
                            break
                        }
                    }
                }
                let raw = lines[i...endIdx].joined(separator: lineEnding)
                rawBlocks.append(
                    BrulionBlockNode(
                        id: id,
                        index: rawBlocks.count,
                        lineIndex: i,
                        lineCount: endIdx - i + 1,
                        kind: .math,
                        indentLevel: indentLevel,
                        indentPrefix: indentPrefix,
                        prefix: "$$",
                        marker: "$$",
                        headingLevel: 0,
                        isChecked: false,
                        content: raw,
                        rawBlock: raw,
                        isCollapsed: collapsed,
                        hasChildren: false,
                        inlineSpans: [
                            BrulionInlineSpan(id: "\(id)-s0", kind: .text, rawText: raw, displayText: raw),
                        ]
                    )
                )
                i = endIdx + 1
                continue
            }

            // Horizontal rule (`---`, `***`, `___`)
            if isHorizontalRule(trimmed) {
                rawBlocks.append(
                    BrulionBlockNode(
                        id: id,
                        index: rawBlocks.count,
                        lineIndex: i,
                        lineCount: 1,
                        kind: .horizontalRule,
                        indentLevel: indentLevel,
                        indentPrefix: indentPrefix,
                        prefix: trimmed,
                        marker: trimmed,
                        headingLevel: 0,
                        isChecked: false,
                        content: trimmed,
                        rawBlock: line,
                        isCollapsed: false,
                        hasChildren: false,
                        inlineSpans: [
                            BrulionInlineSpan(id: "\(id)-s0", kind: .text, rawText: trimmed, displayText: trimmed),
                        ]
                    )
                )
                i += 1
                continue
            }

            // Heading (`# ` .. `###### `)
            if let heading = parseHeading(trimmed) {
                rawBlocks.append(
                    BrulionBlockNode(
                        id: id,
                        index: rawBlocks.count,
                        lineIndex: i,
                        lineCount: 1,
                        kind: .heading,
                        indentLevel: indentLevel,
                        indentPrefix: indentPrefix,
                        prefix: heading.prefix,
                        marker: "H\(heading.level)",
                        headingLevel: heading.level,
                        isChecked: false,
                        content: heading.content,
                        rawBlock: line,
                        isCollapsed: collapsed,
                        hasChildren: false,
                        inlineSpans: parseInlineSpans(heading.content, idPrefix: id)
                    )
                )
                i += 1
                continue
            }

            // Task item (`- [ ] `, `- [x] `, `* [X] `, `+ [ ] `)
            if let task = parseTask(trimmed) {
                rawBlocks.append(
                    BrulionBlockNode(
                        id: id,
                        index: rawBlocks.count,
                        lineIndex: i,
                        lineCount: 1,
                        kind: .task,
                        indentLevel: indentLevel,
                        indentPrefix: indentPrefix,
                        prefix: task.prefix,
                        marker: task.marker,
                        headingLevel: 0,
                        isChecked: task.isChecked,
                        content: task.content,
                        rawBlock: line,
                        isCollapsed: collapsed,
                        hasChildren: false,
                        inlineSpans: parseInlineSpans(task.content, idPrefix: id)
                    )
                )
                i += 1
                continue
            }

            // Bullet list item (`- `, `* `, `+ `)
            if let bullet = parseBullet(trimmed) {
                rawBlocks.append(
                    BrulionBlockNode(
                        id: id,
                        index: rawBlocks.count,
                        lineIndex: i,
                        lineCount: 1,
                        kind: .bullet,
                        indentLevel: indentLevel,
                        indentPrefix: indentPrefix,
                        prefix: bullet.prefix,
                        marker: bullet.marker,
                        headingLevel: 0,
                        isChecked: false,
                        content: bullet.content,
                        rawBlock: line,
                        isCollapsed: collapsed,
                        hasChildren: false,
                        inlineSpans: parseInlineSpans(bullet.content, idPrefix: id)
                    )
                )
                i += 1
                continue
            }

            // Ordered list item (`1. `, `2) `)
            if let ordered = parseOrdered(trimmed) {
                rawBlocks.append(
                    BrulionBlockNode(
                        id: id,
                        index: rawBlocks.count,
                        lineIndex: i,
                        lineCount: 1,
                        kind: .ordered,
                        indentLevel: indentLevel,
                        indentPrefix: indentPrefix,
                        prefix: ordered.prefix,
                        marker: ordered.marker,
                        headingLevel: 0,
                        isChecked: false,
                        content: ordered.content,
                        rawBlock: line,
                        isCollapsed: collapsed,
                        hasChildren: false,
                        inlineSpans: parseInlineSpans(ordered.content, idPrefix: id)
                    )
                )
                i += 1
                continue
            }

            // Callout (`> [!TYPE] title` + continuation `>` lines)
            if let callout = parseCallout(trimmed) {
                var endIdx = i
                if i + 1 < lines.count {
                    for j in (i + 1)..<lines.count {
                        let (_, _, nextTrimmed) = splitIndent(lines[j])
                        if nextTrimmed.hasPrefix(">") {
                            endIdx = j
                        } else {
                            break
                        }
                    }
                }
                let count = endIdx - i + 1
                let raw = lines[i...endIdx].joined(separator: lineEnding)
                let display = count == 1 ? callout.title : raw
                rawBlocks.append(
                    BrulionBlockNode(
                        id: id,
                        index: rawBlocks.count,
                        lineIndex: i,
                        lineCount: count,
                        kind: .callout,
                        indentLevel: indentLevel,
                        indentPrefix: indentPrefix,
                        prefix: callout.prefix,
                        marker: callout.marker,
                        headingLevel: 0,
                        isChecked: false,
                        content: display,
                        rawBlock: raw,
                        isCollapsed: collapsed,
                        hasChildren: false,
                        inlineSpans: parseInlineSpans(display, idPrefix: id)
                    )
                )
                i = endIdx + 1
                continue
            }

            // Blockquote (`> ` or bare `>`)
            if let quote = parseQuote(trimmed) {
                rawBlocks.append(
                    BrulionBlockNode(
                        id: id,
                        index: rawBlocks.count,
                        lineIndex: i,
                        lineCount: 1,
                        kind: .quote,
                        indentLevel: indentLevel,
                        indentPrefix: indentPrefix,
                        prefix: quote.prefix,
                        marker: ">",
                        headingLevel: 0,
                        isChecked: false,
                        content: quote.content,
                        rawBlock: line,
                        isCollapsed: collapsed,
                        hasChildren: false,
                        inlineSpans: parseInlineSpans(quote.content, idPrefix: id)
                    )
                )
                i += 1
                continue
            }

            // Pipe table (header row + separator row + subsequent pipe rows)
            if looksLikeTableRow(trimmed),
               i + 1 < lines.count,
               looksLikeTableSeparator(splitIndent(lines[i + 1]).trimmed)
            {
                var endIdx = i + 1
                if i + 2 < lines.count {
                    for j in (i + 2)..<lines.count {
                        let (_, _, nextTrimmed) = splitIndent(lines[j])
                        if nextTrimmed.isEmpty || !looksLikeTableRow(nextTrimmed) {
                            break
                        }
                        endIdx = j
                    }
                }
                let raw = lines[i...endIdx].joined(separator: lineEnding)
                rawBlocks.append(
                    BrulionBlockNode(
                        id: id,
                        index: rawBlocks.count,
                        lineIndex: i,
                        lineCount: endIdx - i + 1,
                        kind: .table,
                        indentLevel: indentLevel,
                        indentPrefix: indentPrefix,
                        prefix: "",
                        marker: "table",
                        headingLevel: 0,
                        isChecked: false,
                        content: raw,
                        rawBlock: raw,
                        isCollapsed: collapsed,
                        hasChildren: false,
                        inlineSpans: parseInlineSpans(raw, idPrefix: id)
                    )
                )
                i = endIdx + 1
                continue
            }

            // Plain paragraph line
            rawBlocks.append(
                BrulionBlockNode(
                    id: id,
                    index: rawBlocks.count,
                    lineIndex: i,
                    lineCount: 1,
                    kind: .paragraph,
                    indentLevel: indentLevel,
                    indentPrefix: indentPrefix,
                    prefix: "",
                    marker: "",
                    headingLevel: 0,
                    isChecked: false,
                    content: trimmed,
                    rawBlock: line,
                    isCollapsed: false,
                    hasChildren: false,
                    inlineSpans: parseInlineSpans(trimmed, idPrefix: id)
                )
            )
            i += 1
        }

        // Compute `hasChildren` for headings and nested outline items.
        var finalized: [BrulionBlockNode] = []
        finalized.reserveCapacity(rawBlocks.count)
        for idx in 0..<rawBlocks.count {
            let node = rawBlocks[idx]
            let children = computeHasChildren(rawBlocks, at: idx)
            if children == node.hasChildren {
                finalized.append(node)
            } else {
                finalized.append(
                    BrulionBlockNode(
                        id: node.id,
                        index: node.index,
                        lineIndex: node.lineIndex,
                        lineCount: node.lineCount,
                        kind: node.kind,
                        indentLevel: node.indentLevel,
                        indentPrefix: node.indentPrefix,
                        prefix: node.prefix,
                        marker: node.marker,
                        headingLevel: node.headingLevel,
                        isChecked: node.isChecked,
                        content: node.content,
                        rawBlock: node.rawBlock,
                        isCollapsed: node.isCollapsed,
                        hasChildren: children,
                        inlineSpans: node.inlineSpans
                    )
                )
            }
        }

        return BrulionParsedDocument(
            lineEnding: lineEnding,
            endsWithNewline: endsWithNewline,
            blocks: finalized
        )
    }

    public static func serialize(_ doc: BrulionParsedDocument) -> String {
        guard !doc.blocks.isEmpty else { return "" }
        var parts: [String] = []
        parts.reserveCapacity(doc.blocks.count)
        for block in doc.blocks {
            parts.append(block.rawBlock)
        }
        var output = parts.joined(separator: doc.lineEnding)
        if doc.endsWithNewline {
            output.append(doc.lineEnding)
        }
        return output
    }

    public static func isBlockHiddenByFold(blocks: [BrulionBlockNode], index: Int) -> Bool {
        guard index > 0 && index < blocks.count else { return false }
        let target = blocks[index]
        var targetHeading = target.kind == .heading ? target.headingLevel : Int.max

        // Check enclosing collapsed heading.
        for i in stride(from: index - 1, through: 0, by: -1) {
            let prev = blocks[i]
            if prev.kind == .heading && prev.headingLevel < targetHeading {
                if prev.isCollapsed {
                    return true
                }
                targetHeading = prev.headingLevel
            }
        }

        // Check enclosing collapsed outline item (bullet / ordered / task).
        if target.kind != .heading && target.kind != .frontmatter {
            var curIndent = target.indentLevel
            for i in stride(from: index - 1, through: 0, by: -1) {
                let prev = blocks[i]
                if prev.kind == .blank {
                    continue
                }
                if prev.kind == .heading || prev.kind == .frontmatter {
                    break
                }
                if prev.indentLevel < curIndent {
                    if (prev.kind == .bullet || prev.kind == .ordered || prev.kind == .task) && prev.isCollapsed {
                        return true
                    }
                    curIndent = prev.indentLevel
                    if curIndent == 0 {
                        break
                    }
                }
            }
        }
        return false
    }

    // MARK: - Inline Span Parser

    public static func parseInlineSpans(_ text: String, idPrefix: String = "s") -> [BrulionInlineSpan] {
        guard !text.isEmpty else { return [] }

        let chars = Array(text)
        let len = chars.count
        var spans: [BrulionInlineSpan] = []
        var plainBuffer = String()

        func flushPlain() {
            if !plainBuffer.isEmpty {
                let s = plainBuffer
                spans.append(BrulionInlineSpan(id: "\(idPrefix)-s\(spans.count)", kind: .text, rawText: s, displayText: s))
                plainBuffer.removeAll(keepingCapacity: true)
            }
        }

        var i = 0
        while i < len {
            let ch = chars[i]

            // Inline code: `...` (must have matching closing fence)
            if ch == "`" {
                var tickCount = 1
                while i + tickCount < len && chars[i + tickCount] == "`" {
                    tickCount += 1
                }
                let fence = String(repeating: "`", count: tickCount)
                if let close = findSubstring(chars, from: i + tickCount, target: Array(fence)),
                   close > i + tickCount
                {
                    flushPlain()
                    let raw = String(chars[i..<(close + tickCount)])
                    let inner = String(chars[(i + tickCount)..<close])
                    spans.append(BrulionInlineSpan(id: "\(idPrefix)-s\(spans.count)", kind: .code, rawText: raw, displayText: inner))
                    i = close + tickCount
                    continue
                }
                plainBuffer.append(fence)
                i += tickCount
                continue
            }

            // Wikilink: [[target]] or [[target|alias]]
            if ch == "[" && i + 1 < len && chars[i + 1] == "[" {
                if let close = findSubstring(chars, from: i + 2, target: ["]", "]"]),
                   close > i + 2
                {
                    let inner = String(chars[(i + 2)..<close])
                    if !inner.contains("\n") && !inner.contains("\r") {
                        let pipeIdx = inner.firstIndex(of: "|")
                        let target = (pipeIdx.map { String(inner[..<$0]) } ?? inner)
                            .trimmingCharacters(in: .whitespaces)
                        let rawDisplay = pipeIdx.map { String(inner[inner.index(after: $0)...]) } ?? target
                        let trimmedDisplay = rawDisplay.trimmingCharacters(in: .whitespaces)
                        let display = trimmedDisplay.isEmpty ? target : trimmedDisplay
                        if !target.isEmpty {
                            flushPlain()
                            let raw = String(chars[i..<(close + 2)])
                            spans.append(
                                BrulionInlineSpan(
                                    id: "\(idPrefix)-s\(spans.count)",
                                    kind: .wikilink,
                                    rawText: raw,
                                    displayText: display,
                                    target: target
                                )
                            )
                            i = close + 2
                            continue
                        }
                    }
                }
            }

            // Block ref embed: ((block-id))
            if ch == "(" && i + 1 < len && chars[i + 1] == "(" {
                if let close = findSubstring(chars, from: i + 2, target: [")", ")"]),
                   close > i + 2
                {
                    let inner = String(chars[(i + 2)..<close]).trimmingCharacters(in: .whitespaces)
                    if !inner.isEmpty && !inner.contains("\n") && !inner.contains(" ") {
                        flushPlain()
                        let raw = String(chars[i..<(close + 2)])
                        spans.append(
                            BrulionInlineSpan(
                                id: "\(idPrefix)-s\(spans.count)",
                                kind: .blockRef,
                                rawText: raw,
                                displayText: inner,
                                target: inner
                            )
                        )
                        i = close + 2
                        continue
                    }
                }
            }

            // Markdown link: [label](url) with safe URL scheme validation and balanced parens
            if ch == "[" {
                if let mid = findSubstring(chars, from: i + 1, target: ["]", "("]),
                   mid > i + 1,
                   let close = findClosingLinkParen(chars, from: mid + 2),
                   close > mid + 2
                {
                    let label = String(chars[(i + 1)..<mid])
                    let url = String(chars[(mid + 2)..<close]).trimmingCharacters(in: .whitespaces)
                    if !label.contains("\n") && !label.contains("]") && !url.contains("\n") && !url.isEmpty {
                        flushPlain()
                        let raw = String(chars[i..<(close + 1)])
                        spans.append(
                            BrulionInlineSpan(
                                id: "\(idPrefix)-s\(spans.count)",
                                kind: .link,
                                rawText: raw,
                                displayText: label,
                                target: url,
                                isSafeUrl: BrulionUrlSafety.isSafeLinkUrl(url)
                            )
                        )
                        i = close + 1
                        continue
                    }
                }
            }

            // Bold: **...** or __...__
            if (ch == "*" || ch == "_") && i + 1 < len && chars[i + 1] == ch {
                let delim: [Character] = [ch, ch]
                if let close = findSubstring(chars, from: i + 2, target: delim),
                   close > i + 2
                {
                    let inner = String(chars[(i + 2)..<close])
                    if !inner.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                        flushPlain()
                        let raw = String(chars[i..<(close + 2)])
                        spans.append(BrulionInlineSpan(id: "\(idPrefix)-s\(spans.count)", kind: .bold, rawText: raw, displayText: inner))
                        i = close + 2
                        continue
                    }
                }
                plainBuffer.append(ch)
                plainBuffer.append(ch)
                i += 2
                continue
            }

            // Italic: *...* or _..._ (not mid-word underscore)
            if ch == "*" || (ch == "_" && (i == 0 || !isLetterOrDigit(chars[i - 1]))) {
                if let close = findClosingSingleDelimiter(chars, from: i + 1, delimiter: ch),
                   close > i + 1
                {
                    let inner = String(chars[(i + 1)..<close])
                    if let first = inner.first, let last = inner.last, !first.isWhitespace, !last.isWhitespace {
                        flushPlain()
                        let raw = String(chars[i..<(close + 1)])
                        spans.append(BrulionInlineSpan(id: "\(idPrefix)-s\(spans.count)", kind: .italic, rawText: raw, displayText: inner))
                        i = close + 1
                        continue
                    }
                }
            }

            // Tag: #tag (Unicode / nested, ignoring mid-word `#`, pure digits, and pure punctuation)
            if ch == "#" && (i == 0 || isTagLeadingBoundary(chars[i - 1])) {
                var end = i + 1
                while end < len && isTagChar(chars[end]) {
                    end += 1
                }
                if end > i + 1 {
                    let body = String(chars[(i + 1)..<end])
                    if body.contains(where: { $0.isLetter }) {
                        flushPlain()
                        let raw = String(chars[i..<end])
                        spans.append(
                            BrulionInlineSpan(
                                id: "\(idPrefix)-s\(spans.count)",
                                kind: .tag,
                                rawText: raw,
                                displayText: raw,
                                target: body
                            )
                        )
                        i = end
                        continue
                    }
                }
            }

            // Obsidian trailing block reference: ^block-id
            if ch == "^" && (i == 0 || chars[i - 1].isWhitespace) {
                var end = i + 1
                while end < len && (isLetterOrDigit(chars[end]) || chars[end] == "-" || chars[end] == "_") {
                    end += 1
                }
                if end > i + 1 && (end == len || chars[end].isWhitespace) {
                    flushPlain()
                    let raw = String(chars[i..<end])
                    let refId = String(chars[(i + 1)..<end])
                    spans.append(
                        BrulionInlineSpan(
                            id: "\(idPrefix)-s\(spans.count)",
                            kind: .blockRef,
                            rawText: raw,
                            displayText: raw,
                            target: refId
                        )
                    )
                    i = end
                    continue
                }
            }

            plainBuffer.append(ch)
            i += 1
        }

        flushPlain()
        return spans
    }

    // MARK: - Structural Outliner Mutations

    public static func toggleTask(markdown: String, blockIndex: Int) -> String {
        let doc = parse(markdown)
        guard blockIndex >= 0 && blockIndex < doc.blocks.count else { return markdown }
        let node = doc.blocks[blockIndex]
        guard node.kind == .task else { return markdown }
        let nextChecked = !node.isChecked
        let nextPrefix = "\(node.marker) [\(nextChecked ? "x" : " ")] "
        let nextRaw = "\(node.indentPrefix)\(nextPrefix)\(node.content)"
        return replacingBlock(in: doc, at: blockIndex, withRaw: nextRaw)
    }

    public static func indentBlock(markdown: String, blockIndex: Int) -> String {
        let doc = parse(markdown)
        guard blockIndex >= 0 && blockIndex < doc.blocks.count else { return markdown }
        let node = doc.blocks[blockIndex]
        guard node.kind != .frontmatter && node.kind != .blank else { return markdown }
        let nextRaw: String
        if node.rawBlock.contains(doc.lineEnding) {
            nextRaw = node.rawBlock
                .components(separatedBy: doc.lineEnding)
                .map { defaultIndentUnit + $0 }
                .joined(separator: doc.lineEnding)
        } else {
            nextRaw = defaultIndentUnit + node.rawBlock
        }
        return replacingBlock(in: doc, at: blockIndex, withRaw: nextRaw)
    }

    public static func outdentBlock(markdown: String, blockIndex: Int) -> String {
        let doc = parse(markdown)
        guard blockIndex >= 0 && blockIndex < doc.blocks.count else { return markdown }
        let node = doc.blocks[blockIndex]
        guard node.kind != .frontmatter && node.kind != .blank && node.indentLevel > 0 else {
            return markdown
        }
        let nextRaw: String
        if node.rawBlock.contains(doc.lineEnding) {
            nextRaw = node.rawBlock
                .components(separatedBy: doc.lineEnding)
                .map(stripOneIndentUnit)
                .joined(separator: doc.lineEnding)
        } else {
            nextRaw = stripOneIndentUnit(node.rawBlock)
        }
        return replacingBlock(in: doc, at: blockIndex, withRaw: nextRaw)
    }

    public static func moveBlockUp(markdown: String, blockIndex: Int) -> String {
        let doc = parse(markdown)
        guard blockIndex > 0 && blockIndex < doc.blocks.count else { return markdown }
        let minAllowed = doc.blocks[0].kind == .frontmatter ? 1 : 0
        guard blockIndex > minAllowed else { return markdown }
        var blocks = doc.blocks
        blocks.swapAt(blockIndex - 1, blockIndex)
        return serialize(BrulionParsedDocument(lineEnding: doc.lineEnding, endsWithNewline: doc.endsWithNewline, blocks: blocks))
    }

    public static func moveBlockDown(markdown: String, blockIndex: Int) -> String {
        let doc = parse(markdown)
        guard blockIndex >= 0 && blockIndex < doc.blocks.count - 1 else { return markdown }
        guard doc.blocks[blockIndex].kind != .frontmatter else { return markdown }
        var blocks = doc.blocks
        blocks.swapAt(blockIndex, blockIndex + 1)
        return serialize(BrulionParsedDocument(lineEnding: doc.lineEnding, endsWithNewline: doc.endsWithNewline, blocks: blocks))
    }

    public static func updateBlockContent(markdown: String, blockIndex: Int, newContent: String) -> String {
        let doc = parse(markdown)
        guard blockIndex >= 0 && blockIndex < doc.blocks.count else { return markdown }
        let node = doc.blocks[blockIndex]
        guard node.isEditableSingleLine else { return markdown }
        let sanitized = newContent
            .replacingOccurrences(of: "\r\n", with: " ")
            .replacingOccurrences(of: "\n", with: " ")
            .replacingOccurrences(of: "\r", with: " ")
        let nextRaw: String
        switch node.kind {
        case .heading:
            nextRaw = "\(node.indentPrefix)\(node.prefix)\(sanitized)"
        case .task:
            nextRaw = "\(node.indentPrefix)\(node.marker) [\(node.isChecked ? "x" : " ")] \(sanitized)"
        case .bullet, .ordered, .quote:
            nextRaw = "\(node.indentPrefix)\(node.prefix)\(sanitized)"
        case .callout:
            if node.lineCount == 1 {
                let body = sanitized.isEmpty ? "" : " \(sanitized)"
                nextRaw = "\(node.indentPrefix)\(node.prefix)\(body)"
            } else {
                nextRaw = node.rawBlock
            }
        default:
            nextRaw = "\(node.indentPrefix)\(sanitized)"
        }
        return replacingBlock(in: doc, at: blockIndex, withRaw: nextRaw)
    }

    public static func insertBlockAfter(
        markdown: String,
        blockIndex: Int,
        kind: BrulionBlockKind = .bullet,
        content: String = ""
    ) -> String {
        let lineText: String
        switch kind {
        case .task:
            lineText = "- [ ] \(content)"
        case .heading:
            lineText = "## \(content)"
        case .ordered:
            lineText = "1. \(content)"
        case .quote:
            lineText = "> \(content)"
        case .paragraph:
            lineText = content
        case .blank:
            lineText = ""
        default:
            lineText = "- \(content)"
        }

        if markdown.isEmpty {
            return lineText
        }

        let doc = parse(markdown)
        var blocks = doc.blocks
        let minInsertIdx = blocks.first?.kind == .frontmatter ? 1 : 0
        let rawInsertIdx = min(max(blockIndex + 1, minInsertIdx), blocks.count)
        let refIndent = (blockIndex >= 0 && blockIndex < blocks.count && blocks[blockIndex].kind != .frontmatter)
            ? blocks[blockIndex].indentPrefix
            : ""
        let newRaw = kind == .blank ? "" : "\(refIndent)\(lineText)"
        let newNode = BrulionBlockNode(
            id: "b-new-\(rawInsertIdx)",
            index: rawInsertIdx,
            lineIndex: rawInsertIdx,
            lineCount: 1,
            kind: kind,
            indentLevel: 0,
            indentPrefix: refIndent,
            prefix: "",
            marker: "",
            headingLevel: 0,
            isChecked: false,
            content: content,
            rawBlock: newRaw,
            isCollapsed: false,
            hasChildren: false,
            inlineSpans: []
        )
        blocks.insert(newNode, at: rawInsertIdx)
        return serialize(BrulionParsedDocument(lineEnding: doc.lineEnding, endsWithNewline: doc.endsWithNewline, blocks: blocks))
    }

    public static func deleteBlock(markdown: String, blockIndex: Int) -> String {
        let doc = parse(markdown)
        guard blockIndex >= 0 && blockIndex < doc.blocks.count else { return markdown }
        // Never allow deleting anchored frontmatter through single-block delete.
        guard doc.blocks[blockIndex].kind != .frontmatter else { return markdown }
        var blocks = doc.blocks
        blocks.remove(at: blockIndex)
        return serialize(BrulionParsedDocument(lineEnding: doc.lineEnding, endsWithNewline: doc.endsWithNewline, blocks: blocks))
    }

    // MARK: - Private Parsing Helpers

    private static func replacingBlock(
        in doc: BrulionParsedDocument,
        at index: Int,
        withRaw raw: String
    ) -> String {
        var blocks = doc.blocks
        let old = blocks[index]
        blocks[index] = BrulionBlockNode(
            id: old.id,
            index: old.index,
            lineIndex: old.lineIndex,
            lineCount: old.lineCount,
            kind: old.kind,
            indentLevel: old.indentLevel,
            indentPrefix: old.indentPrefix,
            prefix: old.prefix,
            marker: old.marker,
            headingLevel: old.headingLevel,
            isChecked: old.isChecked,
            content: old.content,
            rawBlock: raw,
            isCollapsed: old.isCollapsed,
            hasChildren: old.hasChildren,
            inlineSpans: old.inlineSpans
        )
        return serialize(BrulionParsedDocument(lineEnding: doc.lineEnding, endsWithNewline: doc.endsWithNewline, blocks: blocks))
    }

    private static func detectLineEnding(_ text: String) -> String {
        text.contains("\r\n") ? "\r\n" : "\n"
    }

    private static func splitLines(_ text: String) -> [String] {
        var normalized = text.replacingOccurrences(of: "\r\n", with: "\n")
        normalized = normalized.replacingOccurrences(of: "\r", with: "\n")
        if normalized.hasSuffix("\n") {
            normalized.removeLast()
        }
        return normalized.components(separatedBy: "\n")
    }

    private static func isFrontmatterFence(_ line: String) -> Bool {
        line.trimmingCharacters(in: .whitespaces) == "---"
    }

    private static func splitIndent(_ line: String) -> (prefix: String, level: Int, trimmed: String) {
        var spaceEquivalent = 0
        var idx = line.startIndex
        while idx < line.endIndex {
            let ch = line[idx]
            if ch == " " {
                spaceEquivalent += 1
                idx = line.index(after: idx)
            } else if ch == "\t" {
                spaceEquivalent += 2
                idx = line.index(after: idx)
            } else {
                break
            }
        }
        let prefix = String(line[..<idx])
        let trimmed = String(line[idx...])
        return (prefix, spaceEquivalent / 2, trimmed)
    }

    private static func stripOneIndentUnit(_ line: String) -> String {
        if line.hasPrefix("\t") {
            return String(line.dropFirst(1))
        }
        if line.hasPrefix("  ") {
            return String(line.dropFirst(2))
        }
        if line.hasPrefix(" ") {
            return String(line.dropFirst(1))
        }
        return line
    }

    private static func parseCodeFenceOpen(_ trimmed: String) -> (char: Character, length: Int, info: String)? {
        guard let first = trimmed.first, first == "`" || first == "~" else { return nil }
        let chars = Array(trimmed)
        var count = 0
        while count < chars.count && chars[count] == first {
            count += 1
        }
        guard count >= 3 else { return nil }
        let info = String(chars[count...]).trimmingCharacters(in: .whitespaces)
        if first == "`" && info.contains("`") {
            return nil
        }
        return (first, count, info)
    }

    private static func isCodeFenceClose(_ trimmed: String, char: Character, length: Int) -> Bool {
        let chars = Array(trimmed)
        var count = 0
        while count < chars.count && chars[count] == char {
            count += 1
        }
        guard count >= length else { return false }
        let rest = String(chars[count...]).trimmingCharacters(in: .whitespaces)
        return rest.isEmpty
    }

    private static func isHorizontalRule(_ trimmed: String) -> Bool {
        let compact = trimmed.filter { $0 != " " && $0 != "\t" }
        guard compact.count >= 3, let first = compact.first else { return false }
        guard first == "-" || first == "*" || first == "_" else { return false }
        return compact.allSatisfy { $0 == first }
    }

    private static func parseHeading(_ trimmed: String) -> (level: Int, prefix: String, content: String)? {
        let chars = Array(trimmed)
        var hashes = 0
        while hashes < chars.count && hashes < 7 && chars[hashes] == "#" {
            hashes += 1
        }
        guard hashes >= 1 && hashes <= 6 else { return nil }
        guard hashes < chars.count && chars[hashes] == " " else { return nil }
        let prefix = String(chars[0...hashes])
        let content = String(chars[(hashes + 1)...])
        return (hashes, prefix, content)
    }

    private static func parseTask(_ trimmed: String) -> (marker: String, isChecked: Bool, prefix: String, content: String)? {
        let chars = Array(trimmed)
        guard chars.count >= 5 else { return nil }
        let bullet = chars[0]
        guard bullet == "-" || bullet == "*" || bullet == "+" else { return nil }
        guard chars[1] == " " && chars[2] == "[" && chars[4] == "]" else { return nil }
        let state = chars[3]
        guard state == " " || state == "x" || state == "X" else { return nil }
        let hasSpaceAfter = chars.count > 5 && chars[5] == " "
        guard chars.count == 5 || hasSpaceAfter else { return nil }
        let prefixEnd = hasSpaceAfter ? 6 : 5
        let prefix = String(chars[0..<prefixEnd])
        let content = prefixEnd < chars.count ? String(chars[prefixEnd...]) : ""
        return (String(bullet), state != " ", prefix, content)
    }

    private static func parseBullet(_ trimmed: String) -> (marker: String, prefix: String, content: String)? {
        let chars = Array(trimmed)
        guard chars.count >= 2 else { return nil }
        let bullet = chars[0]
        guard (bullet == "-" || bullet == "*" || bullet == "+") && chars[1] == " " else { return nil }
        return (String(bullet), "\(bullet) ", String(chars[2...]))
    }

    private static func parseOrdered(_ trimmed: String) -> (marker: String, prefix: String, content: String)? {
        let chars = Array(trimmed)
        var digits = 0
        while digits < chars.count && chars[digits].isASCII && chars[digits].isNumber {
            digits += 1
        }
        guard digits > 0 && digits + 1 < chars.count else { return nil }
        let punct = chars[digits]
        guard (punct == "." || punct == ")") && chars[digits + 1] == " " else { return nil }
        let marker = String(chars[0...digits])
        let prefix = "\(marker) "
        let content = String(chars[(digits + 2)...])
        return (marker, prefix, content)
    }

    private static func parseCallout(_ trimmed: String) -> (marker: String, prefix: String, title: String)? {
        guard trimmed.hasPrefix(">") else { return nil }
        let afterArrow = trimmed.dropFirst().trimmingCharacters(in: .whitespaces)
        guard afterArrow.hasPrefix("[!"), let close = afterArrow.firstIndex(of: "]") else {
            return nil
        }
        let typeStart = afterArrow.index(afterArrow.startIndex, offsetBy: 2)
        guard typeStart < close else { return nil }
        let calloutType = String(afterArrow[typeStart..<close]).trimmingCharacters(in: .whitespaces)
        guard !calloutType.isEmpty else { return nil }
        let afterBracket = afterArrow[afterArrow.index(after: close)...]
        let title = afterBracket.trimmingCharacters(in: .whitespaces)
        let marker = "[!\(calloutType)]"
        return (marker, "> \(marker)", title)
    }

    private static func parseQuote(_ trimmed: String) -> (prefix: String, content: String)? {
        guard trimmed.hasPrefix(">") else { return nil }
        if trimmed.hasPrefix("> ") {
            return ("> ", String(trimmed.dropFirst(2)))
        }
        return (">", String(trimmed.dropFirst(1)))
    }

    private static func looksLikeTableRow(_ trimmed: String) -> Bool {
        trimmed.contains("|") && (trimmed.hasPrefix("|") || trimmed.hasSuffix("|") || trimmed.components(separatedBy: "|").count >= 3)
    }

    private static func looksLikeTableSeparator(_ trimmed: String) -> Bool {
        guard trimmed.contains("|") && trimmed.contains("-") else { return false }
        let allowed = CharacterSet(charactersIn: "|-: \t")
        return trimmed.unicodeScalars.allSatisfy { allowed.contains($0) }
    }

    private static func computeHasChildren(_ blocks: [BrulionBlockNode], at idx: Int) -> Bool {
        let node = blocks[idx]
        if node.kind == .heading {
            if idx + 1 >= blocks.count { return false }
            for j in (idx + 1)..<blocks.count {
                let next = blocks[j]
                if next.kind == .blank { continue }
                if next.kind == .heading && next.headingLevel <= node.headingLevel {
                    return false
                }
                return true
            }
            return false
        }
        if node.kind == .bullet || node.kind == .ordered || node.kind == .task {
            if idx + 1 >= blocks.count { return false }
            for j in (idx + 1)..<blocks.count {
                let next = blocks[j]
                if next.kind == .blank { continue }
                if next.kind == .heading || next.kind == .frontmatter {
                    return false
                }
                return next.indentLevel > node.indentLevel
            }
        }
        return false
    }

    private static func findClosingLinkParen(_ chars: [Character], from start: Int) -> Int? {
        guard start < chars.count else { return nil }
        var depth = 0
        for idx in start..<chars.count {
            let ch = chars[idx]
            if ch == "\n" || ch == "\r" {
                return nil
            }
            if ch == "(" {
                depth += 1
            } else if ch == ")" {
                if depth == 0 {
                    return idx
                }
                depth -= 1
            }
        }
        return nil
    }

    private static func findSubstring(_ chars: [Character], from start: Int, target: [Character]) -> Int? {
        guard !target.isEmpty && start + target.count <= chars.count else { return nil }
        let limit = chars.count - target.count
        for idx in start...limit {
            var matched = true
            for offset in 0..<target.count where chars[idx + offset] != target[offset] {
                matched = false
                break
            }
            if matched {
                return idx
            }
        }
        return nil
    }

    private static func findClosingSingleDelimiter(
        _ chars: [Character],
        from start: Int,
        delimiter: Character
    ) -> Int? {
        guard start < chars.count else { return nil }
        for idx in start..<chars.count where chars[idx] == delimiter {
            // Skip doubled delimiters (** / __) so bold markers do not prematurely close italic.
            if idx + 1 < chars.count && chars[idx + 1] == delimiter {
                continue
            }
            if delimiter == "_" && idx + 1 < chars.count && isLetterOrDigit(chars[idx + 1]) {
                continue
            }
            return idx
        }
        return nil
    }

    private static func isLetterOrDigit(_ ch: Character) -> Bool {
        ch.isLetter || ch.isNumber
    }

    private static func isTagLeadingBoundary(_ ch: Character) -> Bool {
        ch.isWhitespace || ch == "(" || ch == "[" || ch == "," || ch == ";"
    }

    private static func isTagChar(_ ch: Character) -> Bool {
        ch.isLetter || ch.isNumber || ch == "_" || ch == "-" || ch == "/"
    }
}

// MARK: - Strict PNG Signature & IHDR Validator (PDF Rendering Safety)

/// Strict Base64 + 8-byte PNG signature (`89 50 4E 47 0D 0A 1A 0A`) + IHDR validator
/// preventing spoofed, truncated, or non-PNG bytes from reaching native image decoders.
public enum BrulionPngValidator {
    public static let pngSignature: [UInt8] = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]
    private static let ihdrChunkType: [UInt8] = [0x49, 0x48, 0x44, 0x52] // "IHDR"

    public static func validatePng(data: Data) -> (width: Int, height: Int)? {
        // Minimum PNG header: 8-byte sig + 4-byte length + 4-byte "IHDR" + 13-byte IHDR data + 4-byte CRC = 33 bytes
        guard data.count >= 33 else { return nil }
        let bytes = [UInt8](data.prefix(24))
        for idx in 0..<8 where bytes[idx] != pngSignature[idx] {
            return nil
        }
        let chunkLen = readUInt32BE(bytes, offset: 8)
        guard chunkLen == 13 else { return nil }
        for idx in 0..<4 where bytes[12 + idx] != ihdrChunkType[idx] {
            return nil
        }
        let width = Int(readUInt32BE(bytes, offset: 16))
        let height = Int(readUInt32BE(bytes, offset: 20))
        guard width > 0 && height > 0 && width <= 32_768 && height <= 32_768 else {
            return nil
        }
        return (width: width, height: height)
    }

    public static func decodeAndValidatePng(base64: String) -> (data: Data, width: Int, height: Int)? {
        let compact = base64.filter { $0 != " " && $0 != "\t" && $0 != "\r" && $0 != "\n" }
        guard !compact.isEmpty,
              let decoded = Data(base64Encoded: compact),
              let dims = validatePng(data: decoded)
        else {
            return nil
        }
        return (data: decoded, width: dims.width, height: dims.height)
    }

    private static func readUInt32BE(_ bytes: [UInt8], offset: Int) -> UInt32 {
        (UInt32(bytes[offset]) << 24)
            | (UInt32(bytes[offset + 1]) << 16)
            | (UInt32(bytes[offset + 2]) << 8)
            | UInt32(bytes[offset + 3])
    }
}

// MARK: - Bases YAML & FNV-1a 64-bit CAS Hash Helpers

public enum BrulionBaseYamlHelper {
    /// Matches Blood's `fnv1a64_hex` for `bases.save` compare-and-swap (`expectedHash`).
    public static func fnv1a64Hex(_ text: String) -> String {
        var hash: UInt64 = 0xcbf2_9ce4_8422_2325
        let prime: UInt64 = 0x0000_0100_0000_01b3
        for byte in text.utf8 {
            hash ^= UInt64(byte)
            hash = hash &* prime
        }
        return String(format: "%016llx", hash)
    }

    public static func buildBaseYaml(viewName: String, columns: [String]) -> String {
        let cleanName = viewName.trimmingCharacters(in: .whitespacesAndNewlines)
        let resolvedName = cleanName.isEmpty ? "Table" : cleanName.replacingOccurrences(of: "\n", with: " ")
        var lines = [
            "views:",
            "  - type: table",
            "    name: \(resolvedName)",
            "    order:",
        ]
        var seen = Set<String>()
        for rawCol in columns {
            let col = rawCol.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !col.isEmpty, !seen.contains(col.lowercased()) else { continue }
            seen.insert(col.lowercased())
            lines.append("      - \(col)")
        }
        if seen.isEmpty {
            lines.append("      - file.name")
        }
        return lines.joined(separator: "\n") + "\n"
    }

    public static func isReadOnlyColumn(id: String, isFormula: Bool) -> Bool {
        if isFormula { return true }
        let lower = id.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        return lower == "file" || lower.hasPrefix("file.") || lower.hasPrefix("formula.")
    }

    /// Strips Blood's normalized `note.` column prefix so `bases.saveCells` and new-row
    /// frontmatter write the real property key (`note.status` -> `status`).
    public static func propertyKey(forColumnId columnId: String) -> String {
        let trimmed = columnId.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.lowercased().hasPrefix("note.") && trimmed.count > 5 {
            return String(trimmed.dropFirst(5))
        }
        return trimmed
    }
}

// MARK: - Cross-Platform PNG Image Decoder (macOS AppKit / iOS UIKit)

public enum BrulionPlatformImage {
    /// Converts validated PNG bytes into a SwiftUI `Image` using `NSImage` on macOS
    /// and `UIImage` on iOS. Always validate via `BrulionPngValidator` before calling.
    public static func swiftUIImage(from pngData: Data) -> Image? {
        guard BrulionPngValidator.validatePng(data: pngData) != nil else {
            return nil
        }
        #if os(macOS)
        guard let nsImage = NSImage(data: pngData) else { return nil }
        return Image(nsImage: nsImage)
        #elseif os(iOS)
        guard let uiImage = UIImage(data: pngData) else { return nil }
        return Image(uiImage: uiImage)
        #else
        return nil
        #endif
    }
}
