import Foundation

// MARK: - Generic JSON Decoding Helpers & Envelopes

/// Structured status for decoded Blood/host RPC payloads so views never fall back to raw JSON.
public enum BrulionDecodedPayload<Value: Sendable & Equatable>: Sendable, Equatable {
    case empty
    case loaded(Value)
    case malformed(String)
}

/// Unwrapped Blood `HostReply` or `UiActionReply` envelope.
public struct BrulionEnvelopeSummary: Sendable, Equatable {
    public let ok: Bool
    public let operation: String
    public let errorCode: String
    public let errorMessage: String
    public let innerJson: String?

    public init(
        ok: Bool,
        operation: String,
        errorCode: String,
        errorMessage: String,
        innerJson: String?
    ) {
        self.ok = ok
        self.operation = operation
        self.errorCode = errorCode
        self.errorMessage = errorMessage
        self.innerJson = innerJson
    }

    public var isBoundaryError: Bool {
        !ok && !errorCode.isEmpty
    }

    public var displayMessage: String {
        if !errorMessage.isEmpty {
            return errorMessage
        }
        if !errorCode.isEmpty {
            return errorCode
        }
        return ok ? "OK" : "Unavailable"
    }
}

/// Pure-Foundation JSON helpers resilient to snake_case/camelCase, Blood `Date`/`DateTime` structs,
/// and `HostReply` / `UiActionReply` string-embedded `result_json` payloads.
public enum BrulionJsonCodec {
    public static func parseObject(_ raw: String) -> [String: Any]? {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, let data = trimmed.data(using: .utf8) else {
            return nil
        }
        return (try? JSONSerialization.jsonObject(with: data)) as? [String: Any]
    }

    public static func parseArray(_ raw: String) -> [Any]? {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, let data = trimmed.data(using: .utf8) else {
            return nil
        }
        return (try? JSONSerialization.jsonObject(with: data)) as? [Any]
    }

    public static func parseAny(_ raw: String) -> Any? {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, let data = trimmed.data(using: .utf8) else {
            return nil
        }
        return try? JSONSerialization.jsonObject(with: data)
    }

    public static func unwrapEnvelope(_ raw: String) -> BrulionEnvelopeSummary? {
        guard let obj = parseObject(raw) else { return nil }
        let hasEnvelopeKeys = obj["result_json"] != nil
            || obj["error_code"] != nil
            || obj["error_message"] != nil
            || obj["command"] != nil
            || obj["action"] != nil
        guard hasEnvelopeKeys else { return nil }

        let ok = boolValue(obj, keys: ["ok"]) ?? (stringValue(obj, keys: ["error_code", "code"]).isEmpty)
        let op = stringValue(obj, keys: ["command", "action"])
        let code = stringValue(obj, keys: ["error_code", "code"])
        let msg = stringValue(obj, keys: ["error_message", "message", "error"])
        let inner = obj["result_json"] as? String
        return BrulionEnvelopeSummary(
            ok: ok,
            operation: op,
            errorCode: code,
            errorMessage: msg,
            innerJson: inner
        )
    }

    /// Extracts a human-readable message from any backend error or boundary JSON without exposing raw JSON syntax.
    public static func humanMessage(from raw: String, fallback: String) -> String {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return fallback }
        if let env = unwrapEnvelope(trimmed) {
            if !env.errorMessage.isEmpty && !env.errorCode.isEmpty {
                return "\(env.errorMessage) (\(env.errorCode))"
            }
            if !env.errorMessage.isEmpty {
                return env.errorMessage
            }
            if !env.errorCode.isEmpty {
                return env.errorCode
            }
        }
        if let obj = parseObject(trimmed) {
            let msg = stringValue(obj, keys: ["message", "error_message", "error", "detail"])
            let code = stringValue(obj, keys: ["error_code", "code"])
            if !msg.isEmpty && !code.isEmpty {
                return "\(msg) (\(code))"
            }
            if !msg.isEmpty {
                return msg
            }
            if !code.isEmpty {
                return code
            }
            return fallback
        }
        if trimmed.hasPrefix("{") || trimmed.hasPrefix("[") {
            return fallback
        }
        return trimmed
    }

    public static func stringValue(_ obj: [String: Any], keys: [String], default fallback: String = "") -> String {
        for key in keys {
            if let s = obj[key] as? String {
                return s
            }
            if let num = obj[key] as? NSNumber {
                return num.stringValue
            }
        }
        return fallback
    }

    public static func optionalString(_ obj: [String: Any], keys: [String]) -> String? {
        for key in keys {
            if let s = obj[key] as? String, !s.isEmpty {
                return s
            }
        }
        return nil
    }

    public static func intValue(_ obj: [String: Any], keys: [String], default fallback: Int = 0) -> Int {
        for key in keys {
            if let n = obj[key] as? Int { return n }
            if let n = obj[key] as? UInt64 { return Int(clamping: n) }
            if let n = obj[key] as? NSNumber { return n.intValue }
            if let s = obj[key] as? String, let parsed = Int(s) { return parsed }
        }
        return fallback
    }

    public static func uint64Value(_ obj: [String: Any], keys: [String], default fallback: UInt64 = 0) -> UInt64 {
        for key in keys {
            if let n = obj[key] as? UInt64 { return n }
            if let n = obj[key] as? Int, n >= 0 { return UInt64(n) }
            if let n = obj[key] as? NSNumber { return n.uint64Value }
            if let s = obj[key] as? String, let parsed = UInt64(s) { return parsed }
        }
        return fallback
    }

    public static func doubleValue(_ obj: [String: Any], keys: [String]) -> Double? {
        for key in keys {
            if let d = obj[key] as? Double { return d }
            if let n = obj[key] as? NSNumber { return n.doubleValue }
            if let s = obj[key] as? String, let parsed = Double(s) { return parsed }
        }
        return nil
    }

    public static func boolValue(_ obj: [String: Any], keys: [String]) -> Bool? {
        for key in keys {
            if let b = obj[key] as? Bool { return b }
            if let n = obj[key] as? NSNumber { return n.boolValue }
        }
        return nil
    }

    public static func stringArray(_ obj: [String: Any], keys: [String]) -> [String] {
        for key in keys {
            if let arr = obj[key] as? [String] {
                return arr
            }
            if let arr = obj[key] as? [Any] {
                return arr.compactMap { $0 as? String }
            }
        }
        return []
    }

    /// Formats a Blood `Date` object (`{"year":2026,"month":12,"day":27}`), `DateTime` object
    /// (`{"date":{...},"time":{"hour":9,"minute":30}}`), or ISO string into `YYYY-MM-DD[ HH:MM]`.
    public static func formatBloodDateOrDateTime(_ value: Any?) -> String? {
        guard let value else { return nil }
        if let str = value as? String {
            let trimmed = str.trimmingCharacters(in: .whitespacesAndNewlines)
            return trimmed.isEmpty ? nil : trimmed
        }
        guard let dict = value as? [String: Any] else { return nil }
        if let dateObj = dict["date"] as? [String: Any],
           let dateStr = formatBloodDateObject(dateObj)
        {
            if let timeObj = dict["time"] as? [String: Any],
               let hour = timeObj["hour"] as? NSNumber,
               let minute = timeObj["minute"] as? NSNumber
            {
                let timeStr = String(format: "%02d:%02d", hour.intValue, minute.intValue)
                return "\(dateStr) \(timeStr)"
            }
            return dateStr
        }
        return formatBloodDateObject(dict)
    }

    private static func formatBloodDateObject(_ dict: [String: Any]) -> String? {
        guard let y = (dict["year"] as? NSNumber)?.intValue,
              let m = (dict["month"] as? NSNumber)?.intValue,
              let d = (dict["day"] as? NSNumber)?.intValue
        else {
            return nil
        }
        return String(format: "%04d-%02d-%02d", y, m, d)
    }

    public static func formatByteSize(_ bytes: UInt64) -> String {
        if bytes < 1024 {
            return "\(bytes) B"
        }
        let kb = Double(bytes) / 1024.0
        if kb < 1024.0 {
            return String(format: "%.1f KB", kb)
        }
        let mb = kb / 1024.0
        if mb < 1024.0 {
            return String(format: "%.1f MB", mb)
        }
        return String(format: "%.2f GB", mb / 1024.0)
    }
}

// MARK: - 1. Sidebar Vault Folder & Page Tree (`tree.list`)

public struct VaultPageEntry: Identifiable, Sendable, Equatable, Hashable {
    public let path: String
    public let title: String
    public let folder: String

    public var id: String { path }

    public init(path: String) {
        self.path = path
        if let slashIdx = path.lastIndex(of: "/") {
            self.folder = String(path[..<slashIdx])
            let fileName = String(path[path.index(after: slashIdx)...])
            self.title = Self.stripNoteExtension(fileName)
        } else {
            self.folder = ""
            self.title = Self.stripNoteExtension(path)
        }
    }

    private static func stripNoteExtension(_ fileName: String) -> String {
        if fileName.hasSuffix(".mdenc") {
            return String(fileName.dropLast(6))
        }
        if fileName.hasSuffix(".md") {
            return String(fileName.dropLast(3))
        }
        return fileName
    }
}

public struct VaultFolderNode: Identifiable, Sendable, Equatable {
    public let path: String
    public let name: String
    public let folders: [VaultFolderNode]
    public let pages: [VaultPageEntry]

    public var id: String { path }

    public var totalPageCount: Int {
        pages.count + folders.reduce(0) { $0 + $1.totalPageCount }
    }

    public init(path: String, name: String, folders: [VaultFolderNode], pages: [VaultPageEntry]) {
        self.path = path
        self.name = name
        self.folders = folders
        self.pages = pages
    }
}

public struct VaultFlattenedTreeRow: Identifiable, Sendable, Equatable {
    public enum Kind: Sendable, Equatable {
        case folder(path: String, name: String, totalPageCount: Int, isExpanded: Bool)
        case page(VaultPageEntry)
    }

    public let id: String
    public let depth: Int
    public let kind: Kind

    public init(id: String, depth: Int, kind: Kind) {
        self.id = id
        self.depth = depth
        self.kind = kind
    }
}

public struct VaultTreeSnapshot: Sendable, Equatable {
    public let folders: [VaultFolderNode]
    public let rootPages: [VaultPageEntry]
    public let allPages: [VaultPageEntry]
    public let folderPaths: [String]
    public let decodeError: String?

    public static let empty = VaultTreeSnapshot(
        folders: [],
        rootPages: [],
        allPages: [],
        folderPaths: [],
        decodeError: nil
    )

    public init(
        folders: [VaultFolderNode],
        rootPages: [VaultPageEntry],
        allPages: [VaultPageEntry],
        folderPaths: [String],
        decodeError: String? = nil
    ) {
        self.folders = folders
        self.rootPages = rootPages
        self.allPages = allPages
        self.folderPaths = folderPaths
        self.decodeError = decodeError
    }

    /// Produces a flat pre-order list of visible folder and page rows for non-recursive SwiftUI rendering.
    public func flattenedRows(collapsedFolders: Set<String>) -> [VaultFlattenedTreeRow] {
        var rows: [VaultFlattenedTreeRow] = []
        for folder in folders {
            appendFolder(folder, depth: 0, collapsedFolders: collapsedFolders, into: &rows)
        }
        for page in rootPages {
            rows.append(VaultFlattenedTreeRow(id: "page:\(page.path)", depth: 0, kind: .page(page)))
        }
        return rows
    }

    private func appendFolder(
        _ folder: VaultFolderNode,
        depth: Int,
        collapsedFolders: Set<String>,
        into rows: inout [VaultFlattenedTreeRow]
    ) {
        let isExpanded = !collapsedFolders.contains(folder.path)
        rows.append(
            VaultFlattenedTreeRow(
                id: "folder:\(folder.path)",
                depth: depth,
                kind: .folder(
                    path: folder.path,
                    name: folder.name,
                    totalPageCount: folder.totalPageCount,
                    isExpanded: isExpanded
                )
            )
        )
        guard isExpanded else { return }
        for child in folder.folders {
            appendFolder(child, depth: depth + 1, collapsedFolders: collapsedFolders, into: &rows)
        }
        for page in folder.pages {
            rows.append(VaultFlattenedTreeRow(id: "page:\(page.path)", depth: depth + 1, kind: .page(page)))
        }
    }

    public static func decode(from rawJson: String) -> VaultTreeSnapshot {
        let trimmed = rawJson.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return .empty }
        guard let obj = BrulionJsonCodec.parseObject(trimmed) else {
            return VaultTreeSnapshot(
                folders: [],
                rootPages: [],
                allPages: [],
                folderPaths: [],
                decodeError: "Invalid vault tree response"
            )
        }

        let rawFolders = BrulionJsonCodec.stringArray(obj, keys: ["folders"])
        let rawPages = BrulionJsonCodec.stringArray(obj, keys: ["pages"])
        let pageEntries = rawPages.map(VaultPageEntry.init(path:))

        var allFolderSet = Set<String>()
        for folder in rawFolders where !folder.isEmpty {
            addAncestorFolders(folder, into: &allFolderSet)
        }
        for page in pageEntries where !page.folder.isEmpty {
            addAncestorFolders(page.folder, into: &allFolderSet)
        }

        var pagesByFolder: [String: [VaultPageEntry]] = [:]
        for entry in pageEntries {
            pagesByFolder[entry.folder, default: []].append(entry)
        }

        let sortedFolders = allFolderSet.sorted { $0.localizedCaseInsensitiveCompare($1) == .orderedAscending }
        let topLevelFolders = sortedFolders.filter { !$0.contains("/") }
        let rootNodes = topLevelFolders.map {
            buildFolderNode(path: $0, allFolders: sortedFolders, pagesByFolder: pagesByFolder)
        }
        let rootPages = (pagesByFolder[""] ?? []).sorted {
            $0.title.localizedCaseInsensitiveCompare($1.title) == .orderedAscending
        }

        return VaultTreeSnapshot(
            folders: rootNodes,
            rootPages: rootPages,
            allPages: pageEntries,
            folderPaths: sortedFolders,
            decodeError: nil
        )
    }

    private static func addAncestorFolders(_ path: String, into set: inout Set<String>) {
        let parts = path.split(separator: "/").map(String.init)
        var current = ""
        for part in parts where !part.isEmpty {
            current = current.isEmpty ? part : "\(current)/\(part)"
            set.insert(current)
        }
    }

    private static func buildFolderNode(
        path: String,
        allFolders: [String],
        pagesByFolder: [String: [VaultPageEntry]]
    ) -> VaultFolderNode {
        let prefix = "\(path)/"
        let directChildren = allFolders.filter { candidate in
            guard candidate.hasPrefix(prefix) else { return false }
            let rest = candidate.dropFirst(prefix.count)
            return !rest.isEmpty && !rest.contains("/")
        }
        let childNodes = directChildren.map {
            buildFolderNode(path: $0, allFolders: allFolders, pagesByFolder: pagesByFolder)
        }
        let directPages = (pagesByFolder[path] ?? []).sorted {
            $0.title.localizedCaseInsensitiveCompare($1.title) == .orderedAscending
        }
        let name = path.split(separator: "/").last.map(String.init) ?? path
        return VaultFolderNode(path: path, name: name, folders: childNodes, pages: directPages)
    }
}

// MARK: - 2. Core Workspace Models (`pages.listMeta`, `search.query`, `tags.list`)

public struct PageMetaItem: Identifiable, Sendable, Equatable {
    public let path: String
    public let title: String
    public let folder: String
    public let favorite: Bool
    public let tags: [String]
    public let wordCount: Int
    public let taskCount: Int
    public let linkCount: Int

    public var id: String { path }

    public static func decodeList(from rawJson: String) -> BrulionDecodedPayload<[PageMetaItem]> {
        let trimmed = rawJson.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return .empty }
        guard let arr = BrulionJsonCodec.parseArray(trimmed) else {
            return .malformed("Unable to decode pages list")
        }
        let items: [PageMetaItem] = arr.compactMap { elem in
            guard let obj = elem as? [String: Any] else { return nil }
            let path = BrulionJsonCodec.stringValue(obj, keys: ["path", "id"])
            guard !path.isEmpty else { return nil }
            let title = BrulionJsonCodec.stringValue(obj, keys: ["title"], default: VaultPageEntry(path: path).title)
            let folder = BrulionJsonCodec.stringValue(obj, keys: ["folder"])
            let favorite = BrulionJsonCodec.boolValue(obj, keys: ["favorite"]) ?? false
            let tags = BrulionJsonCodec.stringArray(obj, keys: ["tags"])
            let wordCount = BrulionJsonCodec.intValue(obj, keys: ["word_count", "wordCount"])
            let taskCount = BrulionJsonCodec.intValue(obj, keys: ["task_count", "taskCount"])
            let linkCount = BrulionJsonCodec.intValue(obj, keys: ["link_count", "linkCount"])
            return PageMetaItem(
                path: path,
                title: title,
                folder: folder,
                favorite: favorite,
                tags: tags,
                wordCount: wordCount,
                taskCount: taskCount,
                linkCount: linkCount
            )
        }
        return .loaded(items)
    }
}

public struct SearchHitItem: Identifiable, Sendable, Equatable {
    public let path: String
    public let title: String
    public let score: Int
    public let snippet: String

    public var id: String { "\(path)#\(score)#\(snippet.prefix(24))" }

    public static func decodeList(from rawJson: String) -> BrulionDecodedPayload<[SearchHitItem]> {
        let trimmed = rawJson.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return .empty }
        guard let arr = BrulionJsonCodec.parseArray(trimmed) else {
            return .malformed("Unable to decode search results")
        }
        let items: [SearchHitItem] = arr.compactMap { elem in
            guard let obj = elem as? [String: Any] else { return nil }
            let path = BrulionJsonCodec.stringValue(obj, keys: ["path", "pageId", "id"])
            guard !path.isEmpty else { return nil }
            let title = BrulionJsonCodec.stringValue(obj, keys: ["title"], default: VaultPageEntry(path: path).title)
            let score = BrulionJsonCodec.intValue(obj, keys: ["score"])
            let snippet = BrulionJsonCodec.stringValue(obj, keys: ["snippet", "excerpt", "line"])
            return SearchHitItem(path: path, title: title, score: score, snippet: snippet)
        }
        return .loaded(items)
    }
}

public struct TagSummaryItem: Identifiable, Sendable, Equatable {
    public let tag: String
    public let pageCount: Int
    public let parent: String?
    public let pageIds: [String]

    public var id: String { tag }

    public static func decodeList(from rawJson: String) -> BrulionDecodedPayload<[TagSummaryItem]> {
        let trimmed = rawJson.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return .empty }
        guard let arr = BrulionJsonCodec.parseArray(trimmed) else {
            return .malformed("Unable to decode tags list")
        }
        let items: [TagSummaryItem] = arr.compactMap { elem in
            guard let obj = elem as? [String: Any] else { return nil }
            let tag = BrulionJsonCodec.stringValue(obj, keys: ["tag", "name"])
            guard !tag.isEmpty else { return nil }
            let count = BrulionJsonCodec.intValue(obj, keys: ["page_count", "pageCount", "count"])
            let parent = BrulionJsonCodec.optionalString(obj, keys: ["parent"])
            let pages = BrulionJsonCodec.stringArray(obj, keys: ["page_ids", "pageIds", "pages"])
            return TagSummaryItem(tag: tag, pageCount: max(count, pages.count), parent: parent, pageIds: pages)
        }
        return .loaded(items)
    }
}

// MARK: - 3. Planning & Knowledge Models

public struct CalendarEntryItem: Identifiable, Sendable, Equatable {
    public let date: String
    public let kind: String
    public let title: String
    public let path: String
    public let lineIdx: Int

    public var id: String { "\(date)|\(kind)|\(path)|\(lineIdx)|\(title)" }

    public static func decodeList(from rawJson: String) -> BrulionDecodedPayload<[CalendarEntryItem]> {
        let trimmed = rawJson.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return .empty }
        if let arr = BrulionJsonCodec.parseArray(trimmed) {
            return .loaded(decodeEntries(arr))
        }
        if let obj = BrulionJsonCodec.parseObject(trimmed) {
            if let items = obj["items"] as? [Any] {
                return .loaded(decodeEntries(items))
            }
            if obj.isEmpty {
                return .loaded([])
            }
        }
        return .malformed("Unable to decode calendar range")
    }

    private static func decodeEntries(_ arr: [Any]) -> [CalendarEntryItem] {
        arr.compactMap { elem in
            guard let obj = elem as? [String: Any] else { return nil }
            let date = BrulionJsonCodec.formatBloodDateOrDateTime(obj["date"]) ?? ""
            let kind = BrulionJsonCodec.stringValue(obj, keys: ["kind"], default: "entry")
            let title = BrulionJsonCodec.stringValue(obj, keys: ["title", "text"])
            let path = BrulionJsonCodec.stringValue(obj, keys: ["path", "pageId"])
            let lineIdx = BrulionJsonCodec.intValue(obj, keys: ["line_idx", "lineIdx"])
            guard !date.isEmpty || !title.isEmpty || !path.isEmpty else { return nil }
            return CalendarEntryItem(date: date, kind: kind, title: title, path: path, lineIdx: lineIdx)
        }
    }
}

public struct TaskItem: Identifiable, Sendable, Equatable {
    public let path: String
    public let lineIdx: Int
    public let status: String
    public let priority: String
    public let text: String
    public let dueDate: String?

    public var id: String { "\(path):\(lineIdx)" }

    public var isDone: Bool {
        let lo = status.lowercased()
        return lo == "done" || lo == "cancelled" || lo == "canceled"
    }

    public static func decodeList(from rawJson: String) -> BrulionDecodedPayload<[TaskItem]> {
        let trimmed = rawJson.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return .empty }
        guard let arr = BrulionJsonCodec.parseArray(trimmed) else {
            return .malformed("Unable to decode tasks list")
        }
        let items: [TaskItem] = arr.compactMap { elem in
            guard let obj = elem as? [String: Any] else { return nil }
            let path = BrulionJsonCodec.stringValue(obj, keys: ["path", "pageId"])
            let lineIdx = BrulionJsonCodec.intValue(obj, keys: ["line_idx", "lineIdx", "line"])
            let status = BrulionJsonCodec.stringValue(obj, keys: ["status"], default: "Todo")
            let priority = BrulionJsonCodec.stringValue(obj, keys: ["priority"], default: "None")
            let text = BrulionJsonCodec.stringValue(obj, keys: ["text", "title"])
            let dueDate = BrulionJsonCodec.formatBloodDateOrDateTime(obj["due"])
            guard !path.isEmpty || !text.isEmpty else { return nil }
            return TaskItem(
                path: path,
                lineIdx: lineIdx,
                status: status,
                priority: priority,
                text: text,
                dueDate: dueDate
            )
        }
        return .loaded(items)
    }
}

public struct FlashcardItem: Identifiable, Sendable, Equatable {
    public let id: String
    public let kind: String
    public let question: String
    public let answer: String
    public let deck: String
    public let path: String
    public let context: String
    public let state: String
    public let reps: Int
    public let lapses: Int
    public let dueDate: String?

    public static func decodeList(from rawJson: String) -> BrulionDecodedPayload<[FlashcardItem]> {
        let trimmed = rawJson.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return .empty }
        guard let arr = BrulionJsonCodec.parseArray(trimmed) else {
            return .malformed("Unable to decode due flashcards")
        }
        let items: [FlashcardItem] = arr.compactMap { elem in
            guard let obj = elem as? [String: Any] else { return nil }
            let id = BrulionJsonCodec.stringValue(obj, keys: ["id", "cardId"])
            let question = BrulionJsonCodec.stringValue(obj, keys: ["question", "front"])
            let answer = BrulionJsonCodec.stringValue(obj, keys: ["answer", "back"])
            guard !id.isEmpty || !question.isEmpty else { return nil }
            let kind = BrulionJsonCodec.stringValue(obj, keys: ["kind"], default: "Basic")
            let deck = BrulionJsonCodec.stringValue(obj, keys: ["deck"], default: "Default")
            let path = BrulionJsonCodec.stringValue(obj, keys: ["path", "pageId"])
            let context = BrulionJsonCodec.stringValue(obj, keys: ["context"])
            let cardObj = obj["card"] as? [String: Any] ?? [:]
            let state = BrulionJsonCodec.stringValue(cardObj, keys: ["state"], default: "New")
            let reps = BrulionJsonCodec.intValue(cardObj, keys: ["reps"])
            let lapses = BrulionJsonCodec.intValue(cardObj, keys: ["lapses"])
            let dueDate = BrulionJsonCodec.formatBloodDateOrDateTime(cardObj["due"])
            return FlashcardItem(
                id: id.isEmpty ? "\(path)#\(question.prefix(20))" : id,
                kind: kind,
                question: question,
                answer: answer,
                deck: deck,
                path: path,
                context: context,
                state: state,
                reps: reps,
                lapses: lapses,
                dueDate: dueDate
            )
        }
        return .loaded(items)
    }
}

public struct HabitSummaryItem: Identifiable, Sendable, Equatable {
    public let name: String
    public let schedule: String
    public let totalChecks: Int
    public let currentStreak: Int
    public let longestStreak: Int

    public var id: String { name }

    public static func decodeList(from rawJson: String) -> BrulionDecodedPayload<[HabitSummaryItem]> {
        let trimmed = rawJson.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return .empty }
        if let arr = BrulionJsonCodec.parseArray(trimmed) {
            return .loaded(parseArrayItems(arr))
        }
        if let obj = BrulionJsonCodec.parseObject(trimmed) {
            if let summaries = obj["summaries"] as? [Any] {
                return .loaded(parseArrayItems(summaries))
            }
            if let habits = obj["habits"] as? [Any] {
                return .loaded(parseArrayItems(habits))
            }
            if obj.isEmpty {
                return .loaded([])
            }
        }
        return .malformed("Unable to decode habits summary")
    }

    private static func parseArrayItems(_ arr: [Any]) -> [HabitSummaryItem] {
        arr.compactMap { elem in
            guard let obj = elem as? [String: Any] else { return nil }
            let name = BrulionJsonCodec.stringValue(obj, keys: ["name", "title"])
            guard !name.isEmpty else { return nil }
            let schedule = BrulionJsonCodec.stringValue(obj, keys: ["schedule"], default: "daily")
            let totalChecks = BrulionJsonCodec.intValue(obj, keys: ["total_checks", "totalChecks"])
            let currentStreak = BrulionJsonCodec.intValue(obj, keys: ["current_streak", "currentStreak"])
            let longestStreak = BrulionJsonCodec.intValue(obj, keys: ["longest_streak", "longestStreak"])
            return HabitSummaryItem(
                name: name,
                schedule: schedule,
                totalChecks: totalChecks,
                currentStreak: currentStreak,
                longestStreak: longestStreak
            )
        }
    }
}

public struct GymMuscleVolumeItem: Identifiable, Sendable, Equatable {
    public let weekLabel: String
    public let muscle: String
    public let effectiveSets: Double
    public let tonnageKg: Double

    public var id: String { "\(weekLabel)|\(muscle)" }
}

public struct GymPersonalRecordItem: Identifiable, Sendable, Equatable {
    public let exerciseKey: String
    public let exerciseName: String
    public let maxWeightKg: Double
    public let maxWeightDate: String?
    public let maxE1rmKg: Double
    public let maxE1rmReps: Int

    public var id: String { exerciseKey.isEmpty ? exerciseName : exerciseKey }
}

public struct GymSummaryData: Sendable, Equatable {
    public let sessionCount: Int
    public let totalTonnageKg: Double
    public let muscleVolume: [GymMuscleVolumeItem]
    public let personalRecords: [GymPersonalRecordItem]
    public let weightSampleCount: Int
    public let latestWeightKg: Double?
    public let latestWeightDate: String?
    public let movingAvg7dKg: Double?

    public static let empty = GymSummaryData(
        sessionCount: 0,
        totalTonnageKg: 0,
        muscleVolume: [],
        personalRecords: [],
        weightSampleCount: 0,
        latestWeightKg: nil,
        latestWeightDate: nil,
        movingAvg7dKg: nil
    )

    public static func decode(from rawJson: String) -> BrulionDecodedPayload<GymSummaryData> {
        let trimmed = rawJson.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return .empty }
        guard let obj = BrulionJsonCodec.parseObject(trimmed) else {
            return .malformed("Unable to decode gym summary")
        }
        if obj.isEmpty {
            return .loaded(.empty)
        }

        let sessionCount = BrulionJsonCodec.intValue(obj, keys: ["session_count", "sessionCount"])
        let tonnage = BrulionJsonCodec.doubleValue(obj, keys: ["total_tonnage_kg", "totalTonnageKg"]) ?? 0

        let rawMuscles = (obj["muscle_volume"] as? [Any]) ?? (obj["muscleVolume"] as? [Any]) ?? []
        let muscles: [GymMuscleVolumeItem] = rawMuscles.compactMap { elem in
            guard let m = elem as? [String: Any] else { return nil }
            let week = BrulionJsonCodec.stringValue(m, keys: ["week_label", "weekLabel"])
            let muscle = BrulionJsonCodec.stringValue(m, keys: ["muscle"])
            guard !muscle.isEmpty else { return nil }
            let sets = BrulionJsonCodec.doubleValue(m, keys: ["effective_sets", "effectiveSets"]) ?? 0
            let ton = BrulionJsonCodec.doubleValue(m, keys: ["tonnage_kg", "tonnageKg"]) ?? 0
            return GymMuscleVolumeItem(weekLabel: week, muscle: muscle, effectiveSets: sets, tonnageKg: ton)
        }

        let rawPRs = (obj["personal_records"] as? [Any]) ?? (obj["personalRecords"] as? [Any]) ?? []
        let prs: [GymPersonalRecordItem] = rawPRs.compactMap { elem in
            guard let pr = elem as? [String: Any] else { return nil }
            let key = BrulionJsonCodec.stringValue(pr, keys: ["exercise_key", "exerciseKey"])
            let name = BrulionJsonCodec.stringValue(pr, keys: ["exercise_name", "exerciseName"], default: key)
            guard !name.isEmpty else { return nil }
            let maxW = BrulionJsonCodec.doubleValue(pr, keys: ["max_weight_kg", "maxWeightKg"]) ?? 0
            let maxDate = BrulionJsonCodec.formatBloodDateOrDateTime(pr["max_weight_date"] ?? pr["maxWeightDate"])
            let e1rm = BrulionJsonCodec.doubleValue(pr, keys: ["max_e1rm_kg", "maxE1rmKg"]) ?? 0
            let reps = BrulionJsonCodec.intValue(pr, keys: ["max_e1rm_reps", "maxE1rmReps"])
            return GymPersonalRecordItem(
                exerciseKey: key,
                exerciseName: name,
                maxWeightKg: maxW,
                maxWeightDate: maxDate,
                maxE1rmKg: e1rm,
                maxE1rmReps: reps
            )
        }

        let wt = (obj["weight_trend"] as? [String: Any]) ?? (obj["weightTrend"] as? [String: Any]) ?? [:]
        let weightCount = BrulionJsonCodec.intValue(wt, keys: ["count"])
        let latestKg = BrulionJsonCodec.doubleValue(wt, keys: ["latest_kg", "latestKg"])
        let latestDate = BrulionJsonCodec.formatBloodDateOrDateTime(wt["latest_date"] ?? wt["latestDate"])
        let avg7d = BrulionJsonCodec.doubleValue(wt, keys: ["moving_avg_7d_kg", "movingAvg7dKg"])

        return .loaded(
            GymSummaryData(
                sessionCount: sessionCount,
                totalTonnageKg: tonnage,
                muscleVolume: muscles,
                personalRecords: prs,
                weightSampleCount: weightCount,
                latestWeightKg: latestKg,
                latestWeightDate: latestDate,
                movingAvg7dKg: avg7d
            )
        )
    }
}

public struct CanvasFileItem: Identifiable, Sendable, Equatable {
    public let path: String
    public let name: String

    public var id: String { path }

    public init(path: String) {
        self.path = path
        let fileName = path.split(separator: "/").last.map(String.init) ?? path
        self.name = fileName.hasSuffix(".canvas") ? String(fileName.dropLast(7)) : fileName
    }

    public static func decodeList(from rawJson: String) -> BrulionDecodedPayload<[CanvasFileItem]> {
        let trimmed = rawJson.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return .empty }
        guard let arr = BrulionJsonCodec.parseArray(trimmed) else {
            return .malformed("Unable to decode canvas boards list")
        }
        let items: [CanvasFileItem] = arr.compactMap { elem in
            if let path = elem as? String, !path.isEmpty {
                return CanvasFileItem(path: path)
            }
            if let obj = elem as? [String: Any] {
                let path = BrulionJsonCodec.stringValue(obj, keys: ["path", "id"])
                if !path.isEmpty { return CanvasFileItem(path: path) }
            }
            return nil
        }
        return .loaded(items)
    }
}

public struct CanvasNodeItem: Identifiable, Sendable, Equatable {
    public let id: String
    public let kind: String
    public let x: Double
    public let y: Double
    public let width: Double
    public let height: Double
    public let color: String
    public let text: String
    public let file: String
    public let url: String
    public let label: String

    public init(
        id: String,
        kind: String,
        x: Double,
        y: Double,
        width: Double,
        height: Double,
        color: String = "",
        text: String = "",
        file: String = "",
        url: String = "",
        label: String = ""
    ) {
        self.id = id
        self.kind = kind
        self.x = x
        self.y = y
        self.width = width
        self.height = height
        self.color = color
        self.text = text
        self.file = file
        self.url = url
        self.label = label
    }

    public var displayTitle: String {
        if !label.isEmpty { return label }
        if !text.isEmpty { return text }
        if !file.isEmpty { return file }
        if !url.isEmpty { return url }
        return id
    }
}

public struct CanvasEdgeItem: Identifiable, Sendable, Equatable {
    public let id: String
    public let fromNode: String
    public let toNode: String
    public let label: String

    public init(
        id: String,
        fromNode: String,
        toNode: String,
        label: String = ""
    ) {
        self.id = id
        self.fromNode = fromNode
        self.toNode = toNode
        self.label = label
    }
}

public struct CanvasDocumentData: Sendable, Equatable {
    public let path: String
    public let nodes: [CanvasNodeItem]
    public let edges: [CanvasEdgeItem]

    public init(
        path: String,
        nodes: [CanvasNodeItem],
        edges: [CanvasEdgeItem]
    ) {
        self.path = path
        self.nodes = nodes
        self.edges = edges
    }

    public static func decode(path: String, from rawJson: String) -> BrulionDecodedPayload<CanvasDocumentData> {
        let trimmed = rawJson.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return .empty }
        guard let obj = BrulionJsonCodec.parseObject(trimmed) else {
            return .malformed("Unable to decode canvas document")
        }
        let rawNodes = obj["nodes"] as? [Any] ?? []
        let nodes: [CanvasNodeItem] = rawNodes.compactMap { elem in
            guard let n = elem as? [String: Any] else { return nil }
            let id = BrulionJsonCodec.stringValue(n, keys: ["id"])
            guard !id.isEmpty else { return nil }
            return CanvasNodeItem(
                id: id,
                kind: BrulionJsonCodec.stringValue(n, keys: ["kind", "type"], default: "Text"),
                x: BrulionJsonCodec.doubleValue(n, keys: ["x"]) ?? 0,
                y: BrulionJsonCodec.doubleValue(n, keys: ["y"]) ?? 0,
                width: max(40, BrulionJsonCodec.doubleValue(n, keys: ["width"]) ?? 160),
                height: max(30, BrulionJsonCodec.doubleValue(n, keys: ["height"]) ?? 80),
                color: BrulionJsonCodec.stringValue(n, keys: ["color"]),
                text: BrulionJsonCodec.stringValue(n, keys: ["text"]),
                file: BrulionJsonCodec.stringValue(n, keys: ["file"]),
                url: BrulionJsonCodec.stringValue(n, keys: ["url"]),
                label: BrulionJsonCodec.stringValue(n, keys: ["label"])
            )
        }
        let rawEdges = obj["edges"] as? [Any] ?? []
        let edges: [CanvasEdgeItem] = rawEdges.compactMap { elem in
            guard let e = elem as? [String: Any] else { return nil }
            let from = BrulionJsonCodec.stringValue(e, keys: ["from_node", "fromNode"])
            let to = BrulionJsonCodec.stringValue(e, keys: ["to_node", "toNode"])
            guard !from.isEmpty && !to.isEmpty else { return nil }
            let id = BrulionJsonCodec.stringValue(e, keys: ["id"], default: "\(from)->\(to)")
            let label = BrulionJsonCodec.stringValue(e, keys: ["label"])
            return CanvasEdgeItem(id: id, fromNode: from, toNode: to, label: label)
        }
        return .loaded(CanvasDocumentData(path: path, nodes: nodes, edges: edges))
    }
}

public struct BaseFileItem: Identifiable, Sendable, Equatable {
    public let path: String
    public let name: String

    public var id: String { path }

    public init(path: String) {
        self.path = path
        let fileName = path.split(separator: "/").last.map(String.init) ?? path
        self.name = fileName.hasSuffix(".base") ? String(fileName.dropLast(5)) : fileName
    }

    public static func decodeList(from rawJson: String) -> BrulionDecodedPayload<[BaseFileItem]> {
        let trimmed = rawJson.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return .empty }
        guard let arr = BrulionJsonCodec.parseArray(trimmed) else {
            return .malformed("Unable to decode bases list")
        }
        let items: [BaseFileItem] = arr.compactMap { elem in
            if let path = elem as? String, !path.isEmpty {
                return BaseFileItem(path: path)
            }
            if let obj = elem as? [String: Any] {
                let path = BrulionJsonCodec.stringValue(obj, keys: ["path", "id"])
                if !path.isEmpty { return BaseFileItem(path: path) }
            }
            return nil
        }
        return .loaded(items)
    }
}

public struct BaseColumnItem: Identifiable, Sendable, Equatable {
    public let id: String
    public let label: String
    public let isFormula: Bool

    public var isReadOnly: Bool {
        BrulionBaseYamlHelper.isReadOnlyColumn(id: id, isFormula: isFormula)
    }

    public init(id: String, label: String, isFormula: Bool) {
        self.id = id
        self.label = label
        self.isFormula = isFormula
    }
}

public enum BaseSortDirection: String, CaseIterable, Sendable, Equatable {
    case none
    case asc
    case desc

    public var next: BaseSortDirection {
        switch self {
        case .none: return .asc
        case .asc: return .desc
        case .desc: return .none
        }
    }
}

public struct BaseCellEdit: Sendable, Equatable {
    public let expectedValue: String
    public let newValue: String

    public init(expectedValue: String, newValue: String) {
        self.expectedValue = expectedValue
        self.newValue = newValue
    }
}

public struct BaseEditableRow: Identifiable, Sendable, Equatable {
    public let path: String
    public var title: String
    public var folder: String
    public var valuesByColumn: [String: String]
    public let originalValuesByColumn: [String: String]
    public let isNew: Bool

    public var id: String { path }

    public init(
        path: String,
        title: String,
        folder: String,
        valuesByColumn: [String: String],
        originalValuesByColumn: [String: String],
        isNew: Bool
    ) {
        self.path = path
        self.title = title
        self.folder = folder
        self.valuesByColumn = valuesByColumn
        self.originalValuesByColumn = originalValuesByColumn
        self.isNew = isNew
    }
}

public struct BaseRowItem: Identifiable, Sendable, Equatable {
    public let path: String
    public let title: String
    public let folder: String
    public let valuesByColumn: [String: String]

    public var id: String { path }
}

public struct BaseEvaluationData: Sendable, Equatable {
    public let path: String
    public let viewName: String
    public let viewType: String
    public let notice: String
    public let totalMatched: Int
    public let limited: Bool
    public let columns: [BaseColumnItem]
    public let rows: [BaseRowItem]
    public let yamlHash: String?

    public init(
        path: String,
        viewName: String,
        viewType: String,
        notice: String,
        totalMatched: Int,
        limited: Bool,
        columns: [BaseColumnItem],
        rows: [BaseRowItem],
        yamlHash: String? = nil
    ) {
        self.path = path
        self.viewName = viewName
        self.viewType = viewType
        self.notice = notice
        self.totalMatched = totalMatched
        self.limited = limited
        self.columns = columns
        self.rows = rows
        self.yamlHash = yamlHash
    }

    public static func decode(path: String, from rawJson: String) -> BrulionDecodedPayload<BaseEvaluationData> {
        let trimmed = rawJson.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return .empty }
        guard let obj = BrulionJsonCodec.parseObject(trimmed) else {
            return .malformed("Unable to decode base table")
        }
        let viewName = BrulionJsonCodec.stringValue(obj, keys: ["view_name", "viewName"], default: "Table")
        let viewType = BrulionJsonCodec.stringValue(obj, keys: ["view_type", "viewType"], default: "Table")
        let notice = BrulionJsonCodec.stringValue(obj, keys: ["notice"])
        let totalMatched = BrulionJsonCodec.intValue(obj, keys: ["total_matched", "totalMatched"])
        let limited = BrulionJsonCodec.boolValue(obj, keys: ["limited"]) ?? false
        let yamlHash = BrulionJsonCodec.optionalString(obj, keys: ["hash", "base_hash", "source_hash"])

        let rawCols = obj["columns"] as? [Any] ?? []
        let columns: [BaseColumnItem] = rawCols.compactMap { elem in
            guard let c = elem as? [String: Any] else { return nil }
            let id = BrulionJsonCodec.stringValue(c, keys: ["id"])
            guard !id.isEmpty else { return nil }
            let label = BrulionJsonCodec.stringValue(c, keys: ["label"], default: id)
            let isFormula = BrulionJsonCodec.boolValue(c, keys: ["is_formula", "isFormula"]) ?? false
            return BaseColumnItem(id: id, label: label, isFormula: isFormula)
        }

        let rawRows = obj["rows"] as? [Any] ?? []
        let rows: [BaseRowItem] = rawRows.compactMap { elem in
            guard let r = elem as? [String: Any] else { return nil }
            let rowPath = BrulionJsonCodec.stringValue(r, keys: ["path", "id"])
            guard !rowPath.isEmpty else { return nil }
            let title = BrulionJsonCodec.stringValue(r, keys: ["title"], default: VaultPageEntry(path: rowPath).title)
            let folder = BrulionJsonCodec.stringValue(r, keys: ["folder"])
            var cellMap: [String: String] = [:]
            if let cells = r["cells"] as? [Any] {
                for cellAny in cells {
                    guard let c = cellAny as? [String: Any] else { continue }
                    let cid = BrulionJsonCodec.stringValue(c, keys: ["column_id", "columnId"])
                    if !cid.isEmpty {
                        cellMap[cid] = BrulionJsonCodec.stringValue(c, keys: ["display", "value"])
                    }
                }
            }
            return BaseRowItem(path: rowPath, title: title, folder: folder, valuesByColumn: cellMap)
        }

        return .loaded(
            BaseEvaluationData(
                path: path,
                viewName: viewName,
                viewType: viewType,
                notice: notice,
                totalMatched: max(totalMatched, rows.count),
                limited: limited,
                columns: columns,
                rows: rows,
                yamlHash: yamlHash
            )
        )
    }
}

public struct GraphNodeItem: Identifiable, Sendable, Equatable {
    public let id: String
    public let title: String
    public let degree: Int
}

public struct GraphEdgeItem: Identifiable, Sendable, Equatable {
    public let source: String
    public let target: String

    public var id: String { "\(source)->\(target)" }
}

public struct GraphDataModel: Sendable, Equatable {
    public let nodes: [GraphNodeItem]
    public let edges: [GraphEdgeItem]

    public static let empty = GraphDataModel(nodes: [], edges: [])

    public static func decode(from rawJson: String) -> BrulionDecodedPayload<GraphDataModel> {
        let trimmed = rawJson.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return .empty }
        guard let obj = BrulionJsonCodec.parseObject(trimmed) else {
            return .malformed("Unable to decode graph data")
        }
        if obj.isEmpty {
            return .loaded(.empty)
        }
        let rawNodes = obj["nodes"] as? [Any] ?? []
        let nodes: [GraphNodeItem] = rawNodes.compactMap { elem in
            guard let n = elem as? [String: Any] else { return nil }
            let id = BrulionJsonCodec.stringValue(n, keys: ["id", "path"])
            guard !id.isEmpty else { return nil }
            let title = BrulionJsonCodec.stringValue(n, keys: ["title"], default: VaultPageEntry(path: id).title)
            let degree = BrulionJsonCodec.intValue(n, keys: ["degree"])
            return GraphNodeItem(id: id, title: title, degree: degree)
        }
        let rawEdges = obj["edges"] as? [Any] ?? []
        let edges: [GraphEdgeItem] = rawEdges.compactMap { elem in
            guard let e = elem as? [String: Any] else { return nil }
            let src = BrulionJsonCodec.stringValue(e, keys: ["source", "from"])
            let dst = BrulionJsonCodec.stringValue(e, keys: ["target", "to"])
            guard !src.isEmpty && !dst.isEmpty else { return nil }
            return GraphEdgeItem(source: src, target: dst)
        }
        return .loaded(GraphDataModel(nodes: nodes, edges: edges))
    }
}

// MARK: - 4. Code & Tools Models

public struct AttachmentItem: Identifiable, Sendable, Equatable {
    public let relPath: String
    public let fileName: String
    public let fileExtension: String
    public let sizeBytes: UInt64
    public let referencedBy: [String]

    public var id: String { relPath }

    public var formattedSize: String {
        BrulionJsonCodec.formatByteSize(sizeBytes)
    }

    public static func decodeList(from rawJson: String) -> BrulionDecodedPayload<[AttachmentItem]> {
        let trimmed = rawJson.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return .empty }
        guard let arr = BrulionJsonCodec.parseArray(trimmed) else {
            return .malformed("Unable to decode attachments list")
        }
        let items: [AttachmentItem] = arr.compactMap { elem in
            guard let obj = elem as? [String: Any] else { return nil }
            let relPath = BrulionJsonCodec.stringValue(obj, keys: ["rel_path", "relPath", "path"])
            guard !relPath.isEmpty else { return nil }
            let fileName = BrulionJsonCodec.stringValue(
                obj,
                keys: ["file_name", "fileName", "name"],
                default: relPath.split(separator: "/").last.map(String.init) ?? relPath
            )
            let ext = BrulionJsonCodec.stringValue(obj, keys: ["extension", "ext"])
            let size = BrulionJsonCodec.uint64Value(obj, keys: ["size_bytes", "sizeBytes", "size"])
            let refs = BrulionJsonCodec.stringArray(obj, keys: ["referenced_by", "referencedBy"])
            return AttachmentItem(
                relPath: relPath,
                fileName: fileName,
                fileExtension: ext,
                sizeBytes: size,
                referencedBy: refs
            )
        }
        return .loaded(items)
    }
}

public struct AgentTurnItem: Identifiable, Sendable, Equatable {
    public let id: String
    public let role: String
    public let content: String
    public let createdAt: String
    public let status: String
}

public struct AgentThreadItem: Identifiable, Sendable, Equatable {
    public let id: String
    public let title: String
    public let projectId: String
    public let agent: String
    public let createdAt: String
    public let updatedAt: String
    public let turns: [AgentTurnItem]

    public static func decodeList(from rawJson: String) -> BrulionDecodedPayload<[AgentThreadItem]> {
        let trimmed = rawJson.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return .empty }
        guard let arr = BrulionJsonCodec.parseArray(trimmed) else {
            return .malformed("Unable to decode agent threads")
        }
        let items: [AgentThreadItem] = arr.compactMap { elem in
            guard let obj = elem as? [String: Any] else { return nil }
            let id = BrulionJsonCodec.stringValue(obj, keys: ["id", "threadId"])
            guard !id.isEmpty else { return nil }
            let title = BrulionJsonCodec.stringValue(obj, keys: ["title"], default: id)
            let projectId = BrulionJsonCodec.stringValue(obj, keys: ["project_id", "projectId"])
            let agent = BrulionJsonCodec.stringValue(obj, keys: ["agent", "provider"])
            let createdAt = BrulionJsonCodec.stringValue(obj, keys: ["created_at", "createdAt"])
            let updatedAt = BrulionJsonCodec.stringValue(obj, keys: ["updated_at", "updatedAt"])
            let rawTurns = obj["turns"] as? [Any] ?? []
            let turns: [AgentTurnItem] = rawTurns.enumerated().compactMap { idx, tAny in
                guard let t = tAny as? [String: Any] else { return nil }
                let tid = BrulionJsonCodec.stringValue(t, keys: ["id"], default: "\(id)-turn-\(idx)")
                let role = BrulionJsonCodec.stringValue(t, keys: ["role"], default: "assistant")
                let content = BrulionJsonCodec.stringValue(t, keys: ["content", "text"])
                let tCreated = BrulionJsonCodec.stringValue(t, keys: ["created_at", "createdAt"])
                let tStatus = BrulionJsonCodec.stringValue(t, keys: ["status"], default: "complete")
                return AgentTurnItem(id: tid, role: role, content: content, createdAt: tCreated, status: tStatus)
            }
            return AgentThreadItem(
                id: id,
                title: title,
                projectId: projectId,
                agent: agent,
                createdAt: createdAt,
                updatedAt: updatedAt,
                turns: turns
            )
        }
        return .loaded(items)
    }
}

public struct AgentQueuedPromptItem: Identifiable, Sendable, Equatable {
    public let id: UInt64
    public let text: String
}

public struct AgentStreamStateModel: Sendable, Equatable {
    public let threadId: String
    public let phase: String
    public let activePrompt: String
    public let streamedText: String
    public let pendingPermissionId: String
    public let pendingPermissionSummary: String
    public let lastError: String
    public let queue: [AgentQueuedPromptItem]

    public static let idle = AgentStreamStateModel(
        threadId: "",
        phase: "Idle",
        activePrompt: "",
        streamedText: "",
        pendingPermissionId: "",
        pendingPermissionSummary: "",
        lastError: "",
        queue: []
    )

    public static func decode(from rawJson: String) -> BrulionDecodedPayload<AgentStreamStateModel> {
        let trimmed = rawJson.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return .empty }
        var targetObj: [String: Any]?
        if let env = BrulionJsonCodec.unwrapEnvelope(trimmed) {
            if !env.ok {
                return .malformed(env.displayMessage)
            }
            if let inner = env.innerJson {
                targetObj = BrulionJsonCodec.parseObject(inner)
            }
        } else {
            targetObj = BrulionJsonCodec.parseObject(trimmed)
        }
        guard let obj = targetObj else {
            return .malformed("Unable to decode agent stream state")
        }
        if obj.isEmpty {
            return .loaded(.idle)
        }
        let threadId = BrulionJsonCodec.stringValue(obj, keys: ["thread_id", "threadId"])
        let phase = BrulionJsonCodec.stringValue(obj, keys: ["phase"], default: "Idle")
        let activePrompt = BrulionJsonCodec.stringValue(obj, keys: ["active_prompt", "activePrompt"])
        let streamedText = BrulionJsonCodec.stringValue(obj, keys: ["streamed_text", "streamedText"])
        let permId = BrulionJsonCodec.stringValue(obj, keys: ["pending_permission_id", "pendingPermissionId"])
        let permSummary = BrulionJsonCodec.stringValue(obj, keys: ["pending_permission_summary", "pendingPermissionSummary"])
        let lastError = BrulionJsonCodec.stringValue(obj, keys: ["last_error", "lastError"])
        let rawQueue = obj["queue"] as? [Any] ?? []
        let queue: [AgentQueuedPromptItem] = rawQueue.enumerated().compactMap { idx, qAny in
            guard let q = qAny as? [String: Any] else { return nil }
            let qid = BrulionJsonCodec.uint64Value(q, keys: ["id"], default: UInt64(idx + 1))
            let text = BrulionJsonCodec.stringValue(q, keys: ["text", "prompt"])
            guard !text.isEmpty else { return nil }
            return AgentQueuedPromptItem(id: qid, text: text)
        }
        return .loaded(
            AgentStreamStateModel(
                threadId: threadId,
                phase: phase,
                activePrompt: activePrompt,
                streamedText: streamedText,
                pendingPermissionId: permId,
                pendingPermissionSummary: permSummary,
                lastError: lastError,
                queue: queue
            )
        )
    }
}

public struct ProjectItem: Identifiable, Sendable, Equatable {
    public let id: String
    public let name: String
    public let path: String
    public let pinned: Bool
    public let icon: String
    public let defaultAgent: String
    public let envMode: String
    public let remote: Bool

    public static func decodeList(from rawJson: String) -> BrulionDecodedPayload<[ProjectItem]> {
        let trimmed = rawJson.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return .empty }
        guard let arr = BrulionJsonCodec.parseArray(trimmed) else {
            return .malformed("Unable to decode projects list")
        }
        let items: [ProjectItem] = arr.compactMap { elem in
            guard let obj = elem as? [String: Any] else { return nil }
            let id = BrulionJsonCodec.stringValue(obj, keys: ["id", "path"])
            guard !id.isEmpty else { return nil }
            let name = BrulionJsonCodec.stringValue(obj, keys: ["name"], default: id)
            let path = BrulionJsonCodec.stringValue(obj, keys: ["path"])
            let pinned = BrulionJsonCodec.boolValue(obj, keys: ["pinned"]) ?? false
            let icon = BrulionJsonCodec.stringValue(obj, keys: ["icon"])
            let agent = BrulionJsonCodec.stringValue(obj, keys: ["default_agent", "defaultAgent"])
            let envMode = BrulionJsonCodec.stringValue(obj, keys: ["env_mode", "envMode"], default: "local")
            let remote = BrulionJsonCodec.boolValue(obj, keys: ["remote"]) ?? false
            return ProjectItem(
                id: id,
                name: name,
                path: path,
                pinned: pinned,
                icon: icon,
                defaultAgent: agent,
                envMode: envMode,
                remote: remote
            )
        }
        return .loaded(items)
    }
}

public struct ExtensionItem: Identifiable, Sendable, Equatable {
    public let id: String
    public let name: String
    public let description: String
    public let path: String
    public let kind: String
    public let enabled: Bool
    public let approved: Bool
    public let overridden: Bool
    public let permissions: [String]

    public static func decodeList(from rawJson: String) -> BrulionDecodedPayload<[ExtensionItem]> {
        let trimmed = rawJson.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return .empty }
        guard let arr = BrulionJsonCodec.parseArray(trimmed) else {
            return .malformed("Unable to decode extensions list")
        }
        let items: [ExtensionItem] = arr.compactMap { elem in
            guard let obj = elem as? [String: Any] else { return nil }
            let id = BrulionJsonCodec.stringValue(obj, keys: ["id", "extId"])
            guard !id.isEmpty else { return nil }
            let name = BrulionJsonCodec.stringValue(obj, keys: ["name"], default: id)
            let description = BrulionJsonCodec.stringValue(obj, keys: ["description"])
            let path = BrulionJsonCodec.stringValue(obj, keys: ["path"])
            let kind = BrulionJsonCodec.stringValue(obj, keys: ["kind"], default: "Builtin")
            let enabled = BrulionJsonCodec.boolValue(obj, keys: ["enabled"]) ?? false
            let approved = BrulionJsonCodec.boolValue(obj, keys: ["approved"]) ?? false
            let overridden = BrulionJsonCodec.boolValue(obj, keys: ["overridden"]) ?? false
            let perms = BrulionJsonCodec.stringArray(obj, keys: ["declared_permissions", "declaredPermissions", "permissions"])
            return ExtensionItem(
                id: id,
                name: name,
                description: description,
                path: path,
                kind: kind,
                enabled: enabled,
                approved: approved,
                overridden: overridden,
                permissions: perms
            )
        }
        return .loaded(items)
    }
}

public struct ExtensionViewStatItem: Identifiable, Sendable, Equatable {
    public let label: String
    public let value: String

    public var id: String { "\(label)=\(value)" }
}

public struct ExtensionRenderData: Sendable, Equatable {
    public let extId: String
    public let viewId: String
    public let title: String
    public let stats: [ExtensionViewStatItem]
    public let rows: [String]
    public let statusMessage: String?

    public static func decode(from rawJson: String) -> BrulionDecodedPayload<ExtensionRenderData> {
        let trimmed = rawJson.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return .empty }
        if let env = BrulionJsonCodec.unwrapEnvelope(trimmed), !env.ok {
            return .loaded(
                ExtensionRenderData(
                    extId: "",
                    viewId: "",
                    title: "",
                    stats: [],
                    rows: [],
                    statusMessage: env.displayMessage
                )
            )
        }
        guard let obj = BrulionJsonCodec.parseObject(trimmed) else {
            return .malformed("Unable to decode extension view")
        }
        if obj.isEmpty { return .empty }
        if let errMsg = BrulionJsonCodec.optionalString(obj, keys: ["message", "error_message", "error"]),
           obj["title"] == nil && obj["rows"] == nil
        {
            let code = BrulionJsonCodec.stringValue(obj, keys: ["error_code", "code"])
            let summary = code.isEmpty ? errMsg : "\(errMsg) (\(code))"
            return .loaded(
                ExtensionRenderData(
                    extId: "",
                    viewId: "",
                    title: "",
                    stats: [],
                    rows: [],
                    statusMessage: summary
                )
            )
        }
        let extId = BrulionJsonCodec.stringValue(obj, keys: ["ext_id", "extId"])
        let viewId = BrulionJsonCodec.stringValue(obj, keys: ["view_id", "viewId"], default: "overview")
        let title = BrulionJsonCodec.stringValue(obj, keys: ["title"], default: extId)
        let rawStats = obj["stats"] as? [Any] ?? []
        let stats: [ExtensionViewStatItem] = rawStats.compactMap { elem in
            guard let s = elem as? [String: Any] else { return nil }
            let label = BrulionJsonCodec.stringValue(s, keys: ["label"])
            let val = BrulionJsonCodec.stringValue(s, keys: ["value"])
            guard !label.isEmpty || !val.isEmpty else { return nil }
            return ExtensionViewStatItem(label: label, value: val)
        }
        let rows = BrulionJsonCodec.stringArray(obj, keys: ["rows"])
        return .loaded(
            ExtensionRenderData(
                extId: extId,
                viewId: viewId,
                title: title,
                stats: stats,
                rows: rows,
                statusMessage: nil
            )
        )
    }
}

public struct PdfStatusSummary: Sendable, Equatable {
    public let path: String
    public let annotationCount: Int
    public let statusMessage: String
    public let isBoundaryBlocked: Bool

    public static let empty = PdfStatusSummary(
        path: "",
        annotationCount: 0,
        statusMessage: "",
        isBoundaryBlocked: false
    )

    public static func decode(from rawJson: String) -> BrulionDecodedPayload<PdfStatusSummary> {
        let trimmed = rawJson.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return .empty }
        if let env = BrulionJsonCodec.unwrapEnvelope(trimmed) {
            if !env.ok {
                return .loaded(
                    PdfStatusSummary(
                        path: "",
                        annotationCount: 0,
                        statusMessage: env.displayMessage,
                        isBoundaryBlocked: true
                    )
                )
            }
            if let inner = env.innerJson, let innerObj = BrulionJsonCodec.parseObject(inner) {
                return .loaded(parseInner(innerObj))
            }
        }
        guard let obj = BrulionJsonCodec.parseObject(trimmed) else {
            return .malformed("Unable to decode PDF metadata")
        }
        if obj.isEmpty { return .empty }
        return .loaded(parseInner(obj))
    }

    private static func parseInner(_ obj: [String: Any]) -> PdfStatusSummary {
        let path = BrulionJsonCodec.stringValue(obj, keys: ["path"])
        let count = BrulionJsonCodec.intValue(obj, keys: ["annotationCount", "annotation_count"])
        let err = BrulionJsonCodec.stringValue(obj, keys: ["error_message", "message", "error_code"])
        return PdfStatusSummary(
            path: path,
            annotationCount: count,
            statusMessage: err.isEmpty ? "Metadata ready" : err,
            isBoundaryBlocked: !err.isEmpty
        )
    }
}

public struct PdfRenderedPage: Sendable, Equatable {
    public let path: String
    public let page: Int
    public let dpi: Int
    public let width: Int
    public let height: Int
    public let renderer: String
    public let byteLen: Int
    public let pngData: Data

    public init(
        path: String,
        page: Int,
        dpi: Int,
        width: Int,
        height: Int,
        renderer: String,
        byteLen: Int,
        pngData: Data
    ) {
        self.path = path
        self.page = page
        self.dpi = dpi
        self.width = width
        self.height = height
        self.renderer = renderer
        self.byteLen = byteLen
        self.pngData = pngData
    }
}

public struct WebViewerStatusSummary: Sendable, Equatable {
    public let url: String
    public let ok: Bool
    public let errorCode: String
    public let message: String

    public static let empty = WebViewerStatusSummary(url: "", ok: false, errorCode: "", message: "")

    public static func decode(url: String, from rawJson: String) -> BrulionDecodedPayload<WebViewerStatusSummary> {
        let trimmed = rawJson.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return .empty }
        if let env = BrulionJsonCodec.unwrapEnvelope(trimmed) {
            return .loaded(
                WebViewerStatusSummary(
                    url: url,
                    ok: env.ok,
                    errorCode: env.errorCode,
                    message: env.displayMessage
                )
            )
        }
        guard let obj = BrulionJsonCodec.parseObject(trimmed) else {
            return .malformed("Unable to decode web viewer status")
        }
        if obj.isEmpty { return .empty }
        let ok = BrulionJsonCodec.boolValue(obj, keys: ["ok"]) ?? false
        let code = BrulionJsonCodec.stringValue(obj, keys: ["error_code", "code"])
        let msg = BrulionJsonCodec.stringValue(obj, keys: ["error_message", "message"], default: ok ? "Connected" : code)
        return .loaded(WebViewerStatusSummary(url: url, ok: ok, errorCode: code, message: msg))
    }
}

// MARK: - 5. Auxiliary & Settings Models

public struct BackupEntryItem: Identifiable, Sendable, Equatable {
    public let id: String
    public let createdAt: String
    public let noteCount: Int
    public let totalBytes: UInt64
    public let manifestChecksum: String
    public let filePath: String

    public var formattedSize: String {
        BrulionJsonCodec.formatByteSize(totalBytes)
    }

    public static func decodeList(from rawJson: String) -> BrulionDecodedPayload<[BackupEntryItem]> {
        let trimmed = rawJson.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return .empty }
        guard let arr = BrulionJsonCodec.parseArray(trimmed) else {
            return .malformed("Unable to decode backups list")
        }
        let items: [BackupEntryItem] = arr.compactMap { elem in
            guard let obj = elem as? [String: Any] else { return nil }
            let id = BrulionJsonCodec.stringValue(obj, keys: ["id", "backup_id", "backupId"])
            guard !id.isEmpty else { return nil }
            let created = BrulionJsonCodec.stringValue(obj, keys: ["created_at", "createdAt"])
            let count = BrulionJsonCodec.intValue(obj, keys: ["note_count", "noteCount"])
            let bytes = BrulionJsonCodec.uint64Value(obj, keys: ["total_bytes", "totalBytes", "sizeBytes"])
            let checksum = BrulionJsonCodec.stringValue(obj, keys: ["manifest_checksum", "manifestChecksum"])
            let filePath = BrulionJsonCodec.stringValue(obj, keys: ["file_path", "filePath"])
            return BackupEntryItem(
                id: id,
                createdAt: created,
                noteCount: count,
                totalBytes: bytes,
                manifestChecksum: checksum,
                filePath: filePath
            )
        }
        return .loaded(items)
    }
}

public struct DiagnosticLogItem: Identifiable, Sendable, Equatable {
    public let seq: UInt64
    public let level: String
    public let source: String
    public let message: String

    public var id: String { "\(seq)-\(source)-\(level)" }

    public static func decodeList(from rawJson: String) -> BrulionDecodedPayload<[DiagnosticLogItem]> {
        let trimmed = rawJson.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return .empty }
        var arraySource: [Any]?
        if let env = BrulionJsonCodec.unwrapEnvelope(trimmed) {
            if !env.ok {
                return .malformed(env.displayMessage)
            }
            if let inner = env.innerJson {
                arraySource = BrulionJsonCodec.parseArray(inner)
            }
        } else {
            arraySource = BrulionJsonCodec.parseArray(trimmed)
        }
        guard let arr = arraySource else {
            return .malformed("Unable to decode diagnostic logs")
        }
        let items: [DiagnosticLogItem] = arr.enumerated().compactMap { idx, elem in
            guard let obj = elem as? [String: Any] else { return nil }
            let seq = BrulionJsonCodec.uint64Value(obj, keys: ["seq"], default: UInt64(idx + 1))
            let level = BrulionJsonCodec.stringValue(obj, keys: ["level"], default: "info")
            let source = BrulionJsonCodec.stringValue(obj, keys: ["source"], default: "host")
            let msg = BrulionJsonCodec.stringValue(obj, keys: ["message", "msg"])
            guard !msg.isEmpty || !source.isEmpty else { return nil }
            return DiagnosticLogItem(seq: seq, level: level, source: source, message: msg)
        }
        return .loaded(items)
    }
}

public struct VimStatusSummary: Sendable, Equatable {
    public let mode: String
    public let cursorLine: Int
    public let cursorCol: Int
    public let registerText: String
    public let dirty: Bool
    public let commandOut: String
    public let lineCount: Int

    public static let idle = VimStatusSummary(
        mode: "Normal",
        cursorLine: 0,
        cursorCol: 0,
        registerText: "",
        dirty: false,
        commandOut: "",
        lineCount: 0
    )

    public static func decode(from rawJson: String) -> BrulionDecodedPayload<VimStatusSummary> {
        let trimmed = rawJson.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return .empty }
        guard let obj = BrulionJsonCodec.parseObject(trimmed) else {
            return .malformed("Unable to decode Vim state")
        }
        if obj.isEmpty { return .loaded(.idle) }
        let mode = BrulionJsonCodec.stringValue(obj, keys: ["mode"], default: "Normal")
        let line = BrulionJsonCodec.intValue(obj, keys: ["cursor_line", "cursorLine"])
        let col = BrulionJsonCodec.intValue(obj, keys: ["cursor_col", "cursorCol"])
        let reg = BrulionJsonCodec.stringValue(obj, keys: ["register"])
        let dirty = BrulionJsonCodec.boolValue(obj, keys: ["dirty"]) ?? false
        let cmdOut = BrulionJsonCodec.stringValue(obj, keys: ["command_out", "commandOut"])
        let lines = BrulionJsonCodec.stringArray(obj, keys: ["lines"])
        return .loaded(
            VimStatusSummary(
                mode: mode,
                cursorLine: line,
                cursorCol: col,
                registerText: reg,
                dirty: dirty,
                commandOut: cmdOut,
                lineCount: lines.count
            )
        )
    }
}

public struct RemindersStatusSummary: Sendable, Equatable {
    public let dismissedCount: Int
    public let caldavEventCount: Int
    public let statusMessage: String?

    public static let empty = RemindersStatusSummary(dismissedCount: 0, caldavEventCount: 0, statusMessage: nil)

    public static func decode(from rawJson: String) -> BrulionDecodedPayload<RemindersStatusSummary> {
        let trimmed = rawJson.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return .empty }
        var obj: [String: Any]?
        if let env = BrulionJsonCodec.unwrapEnvelope(trimmed) {
            if !env.ok {
                return .loaded(RemindersStatusSummary(dismissedCount: 0, caldavEventCount: 0, statusMessage: env.displayMessage))
            }
            if let inner = env.innerJson {
                obj = BrulionJsonCodec.parseObject(inner)
            }
        } else {
            obj = BrulionJsonCodec.parseObject(trimmed)
        }
        guard let target = obj else {
            return .malformed("Unable to decode reminders status")
        }
        if target.isEmpty { return .loaded(.empty) }
        let dismissed = BrulionJsonCodec.intValue(target, keys: ["dismissedCount", "dismissed_count"])
        let caldav = BrulionJsonCodec.intValue(target, keys: ["caldavEventCount", "caldav_event_count"])
        return .loaded(RemindersStatusSummary(dismissedCount: dismissed, caldavEventCount: caldav, statusMessage: nil))
    }
}

public struct IoFormatItem: Identifiable, Sendable, Equatable {
    public let id: String
    public let name: String
    public let extensions: [String]
    public let canImport: Bool
    public let canExport: Bool

    public static func decodeList(from rawJson: String) -> BrulionDecodedPayload<[IoFormatItem]> {
        let trimmed = rawJson.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return .empty }
        guard let arr = BrulionJsonCodec.parseArray(trimmed) else {
            return .malformed("Unable to decode import/export formats")
        }
        let items: [IoFormatItem] = arr.compactMap { elem in
            guard let obj = elem as? [String: Any] else { return nil }
            let id = BrulionJsonCodec.stringValue(obj, keys: ["id"])
            let name = BrulionJsonCodec.stringValue(obj, keys: ["name"], default: id)
            guard !id.isEmpty || !name.isEmpty else { return nil }
            let exts = BrulionJsonCodec.stringArray(obj, keys: ["extensions"])
            let canImport = BrulionJsonCodec.boolValue(obj, keys: ["can_import", "canImport"]) ?? false
            let canExport = BrulionJsonCodec.boolValue(obj, keys: ["can_export", "canExport"]) ?? false
            return IoFormatItem(
                id: id.isEmpty ? name : id,
                name: name,
                extensions: exts,
                canImport: canImport,
                canExport: canExport
            )
        }
        return .loaded(items)
    }
}

public struct UiStateSummary: Sendable, Equatable {
    public let activeVault: String
    public let locale: String
    public let surface: String
    public let destination: String
    public let activePage: String?
    public let focusMode: Bool
    public let appLocked: Bool
    public let overlayDepth: Int
    public let windowHoldCount: Int
    public let dirtyPaths: [String]
    public let tabs: [String]

    public static let empty = UiStateSummary(
        activeVault: "",
        locale: "en",
        surface: "nocny2",
        destination: "page",
        activePage: nil,
        focusMode: false,
        appLocked: false,
        overlayDepth: 0,
        windowHoldCount: 0,
        dirtyPaths: [],
        tabs: []
    )

    public static func decode(from rawJson: String) -> BrulionDecodedPayload<UiStateSummary> {
        let trimmed = rawJson.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return .empty }
        guard let obj = BrulionJsonCodec.parseObject(trimmed) else {
            return .malformed("Unable to decode UI state")
        }
        if obj.isEmpty { return .loaded(.empty) }
        return .loaded(
            UiStateSummary(
                activeVault: BrulionJsonCodec.stringValue(obj, keys: ["active_vault", "activeVault"]),
                locale: BrulionJsonCodec.stringValue(obj, keys: ["locale"], default: "en"),
                surface: BrulionJsonCodec.stringValue(obj, keys: ["surface"], default: "nocny2"),
                destination: BrulionJsonCodec.stringValue(obj, keys: ["destination"], default: "page"),
                activePage: BrulionJsonCodec.optionalString(obj, keys: ["active_page", "activePage"]),
                focusMode: BrulionJsonCodec.boolValue(obj, keys: ["focus_mode", "focusMode"]) ?? false,
                appLocked: BrulionJsonCodec.boolValue(obj, keys: ["app_locked", "appLocked"]) ?? false,
                overlayDepth: BrulionJsonCodec.intValue(obj, keys: ["overlay_depth", "overlayDepth"]),
                windowHoldCount: BrulionJsonCodec.intValue(obj, keys: ["window_hold_count", "windowHoldCount"]),
                dirtyPaths: BrulionJsonCodec.stringArray(obj, keys: ["dirty_paths", "dirtyPaths"]),
                tabs: BrulionJsonCodec.stringArray(obj, keys: ["tabs"])
            )
        )
    }
}

public struct HostEventItem: Identifiable, Sendable, Equatable {
    public let seq: UInt64
    public let kind: String
    public let summary: String

    public var id: String { "\(seq)-\(kind)" }

    public static func decodeList(from rawJson: String) -> BrulionDecodedPayload<[HostEventItem]> {
        let trimmed = rawJson.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return .empty }
        guard let arr = BrulionJsonCodec.parseArray(trimmed) else {
            return .malformed("Unable to decode host events")
        }
        let items: [HostEventItem] = arr.enumerated().compactMap { idx, elem in
            guard let obj = elem as? [String: Any] else { return nil }
            let seq = BrulionJsonCodec.uint64Value(obj, keys: ["seq"], default: UInt64(idx + 1))
            let kind = BrulionJsonCodec.stringValue(obj, keys: ["kind", "type"], default: "Event")
            let rawPayload = BrulionJsonCodec.stringValue(obj, keys: ["payload_json", "payloadJson", "payload"])
            let cleanedPayload = cleanPayloadSummary(rawPayload)
            return HostEventItem(seq: seq, kind: kind, summary: cleanedPayload)
        }
        return .loaded(items)
    }

    private static func cleanPayloadSummary(_ raw: String) -> String {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return "" }
        if trimmed.hasPrefix("\"") && trimmed.hasSuffix("\"") && trimmed.count >= 2,
           let data = trimmed.data(using: .utf8),
           let decoded = try? JSONDecoder().decode(String.self, from: data)
        {
            return decoded
        }
        return BrulionJsonCodec.humanMessage(from: trimmed, fallback: "Updated")
    }
}
