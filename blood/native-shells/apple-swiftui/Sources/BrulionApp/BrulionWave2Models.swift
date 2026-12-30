import CoreGraphics
import Foundation

// MARK: - 1. Interactive Canvas & Graph Viewport State

/// Clamped pan/zoom viewport state shared by the interactive Canvas and Graph surfaces.
/// All coordinates and zoom factors remain strictly finite.
public struct BrulionViewportState: Sendable, Equatable {
    public static let minZoom: Double = 0.25
    public static let maxZoom: Double = 4.0
    public static let defaultZoom: Double = 1.0
    public static let zoomStep: Double = 0.25
    public static let maxPanOffset: Double = 100_000.0

    public private(set) var panX: Double = 0.0
    public private(set) var panY: Double = 0.0
    public private(set) var zoom: Double = defaultZoom

    public init(panX: Double = 0.0, panY: Double = 0.0, zoom: Double = defaultZoom) {
        self.panX = panX.isFinite ? min(max(panX, -Self.maxPanOffset), Self.maxPanOffset) : 0.0
        self.panY = panY.isFinite ? min(max(panY, -Self.maxPanOffset), Self.maxPanOffset) : 0.0
        self.zoom = zoom.isFinite ? min(max(zoom, Self.minZoom), Self.maxZoom) : Self.defaultZoom
    }

    public var zoomPercent: Int {
        Int((zoom * 100.0).rounded())
    }

    public var zoomLabel: String {
        "\(zoomPercent)%"
    }

    public var panLabel: String {
        "(\(Int(panX.rounded())), \(Int(panY.rounded())))"
    }

    public mutating func panBy(dx: Double, dy: Double) {
        if dx.isFinite {
            panX = min(max(panX + dx, -Self.maxPanOffset), Self.maxPanOffset)
        }
        if dy.isFinite {
            panY = min(max(panY + dy, -Self.maxPanOffset), Self.maxPanOffset)
        }
    }

    public mutating func setZoom(_ newZoom: Double) {
        guard newZoom.isFinite else { return }
        zoom = min(max(newZoom, Self.minZoom), Self.maxZoom)
    }

    public mutating func zoomBy(_ delta: Double) {
        guard delta.isFinite else { return }
        setZoom(zoom + delta)
    }

    public mutating func reset() {
        panX = 0.0
        panY = 0.0
        zoom = Self.defaultZoom
    }

    public func worldToScreen(x: Double, y: Double) -> CGPoint {
        CGPoint(x: x * zoom + panX, y: y * zoom + panY)
    }

    public func screenToWorld(_ point: CGPoint) -> CGPoint {
        CGPoint(x: (Double(point.x) - panX) / zoom, y: (Double(point.y) - panY) / zoom)
    }
}

/// Deterministic 2D layout node for the interactive knowledge Graph surface.
public struct BrulionGraphLayoutNode: Identifiable, Sendable, Equatable {
    public let id: String
    public let title: String
    public let degree: Int
    public let x: Double
    public let y: Double

    public init(id: String, title: String, degree: Int, x: Double, y: Double) {
        self.id = id
        self.title = title
        self.degree = degree
        self.x = x
        self.y = y
    }

    public var displayTitle: String {
        let trimmed = title.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? id : trimmed
    }
}

/// Errors thrown while serializing or validating a JSON Canvas 1.0 document.
public enum BrulionCanvasSerializationError: Error, Sendable, Equatable {
    case emptyNodeId
    case duplicateNodeId(String)
    case nonFiniteGeometry(String)
    case unsafeLinkUrl(String)
    case invalidFilePath(String)

    public var message: String {
        switch self {
        case .emptyNodeId:
            return "Canvas node id must be non-empty."
        case .duplicateNodeId(let id):
            return "Duplicate canvas node id '\(id)'."
        case .nonFiniteGeometry(let id):
            return "Canvas node '\(id)' has non-finite geometry."
        case .unsafeLinkUrl(let id):
            return "Canvas link node '\(id)' has disallowed URL."
        case .invalidFilePath(let id):
            return "Canvas file node '\(id)' has an invalid vault path."
        }
    }
}

/// JSON Canvas 1.0 serialization, URL safety, and hit-testing helpers matching `brulion_canvas`.
public enum BrulionCanvasHelpers {
    private static let posixLocale = Locale(identifier: "en_US_POSIX")
    private static let maxCoordLimit: Double = 1_000_000.0

    public static func formatFiniteNumber(_ value: Double) -> String {
        let safe = value.isFinite ? (value == 0.0 ? 0.0 : value) : 0.0
        var formatted = String(format: "%.6f", locale: posixLocale, safe)
        if formatted.contains(".") {
            while formatted.hasSuffix("0") {
                formatted.removeLast()
            }
            if formatted.hasSuffix(".") {
                formatted.removeLast()
            }
        }
        return formatted == "-0" ? "0" : formatted
    }

    public static func normalizeNodeKind(_ raw: String) -> String {
        switch raw.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() {
        case "file": return "file"
        case "link": return "link"
        case "group": return "group"
        default: return "text"
        }
    }

    /// Strict URL validation matching `brulion_canvas::is_safe_canvas_url`.
    /// Rejects control chars, `javascript:`, `data:`, `vbscript:`, `file:`, `blob:`, `about:`.
    public static func isSafeCanvasUrl(_ url: String) -> Bool {
        let trimmed = url.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, trimmed.utf8.count <= 8192 else { return false }
        for scalar in url.unicodeScalars {
            if scalar.value < 0x20 || scalar.value == 0x7f {
                return false
            }
        }

        let chars = Array(trimmed)
        var colonIdx: Int?
        for idx in 0..<chars.count {
            let ch = chars[idx]
            if ch == ":" {
                colonIdx = idx
                break
            }
            if ch == "/" || ch == "?" || ch == "#" {
                break
            }
        }

        guard let cIdx = colonIdx else {
            return true
        }
        guard cIdx > 0 else {
            return false
        }
        let scheme = String(chars[0..<cIdx])
            .replacingOccurrences(of: " ", with: "")
            .lowercased()
        return scheme == "http" || scheme == "https" || scheme == "mailto"
    }

    /// Serializes a `CanvasDocumentData` into canonical JSON Canvas 1.0 accepted by `canvas.save`.
    /// Strips any dangling edges whose endpoints do not exist in `nodes`.
    public static func serializeCanvasJson(_ doc: CanvasDocumentData) throws -> String {
        var nodeIds = Set<String>()
        var nodeParts: [String] = []
        nodeParts.reserveCapacity(doc.nodes.count)

        for node in doc.nodes {
            let id = node.id.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !id.isEmpty else {
                throw BrulionCanvasSerializationError.emptyNodeId
            }
            guard nodeIds.insert(id).inserted else {
                throw BrulionCanvasSerializationError.duplicateNodeId(id)
            }
            guard node.x.isFinite, node.y.isFinite,
                  node.width.isFinite, node.height.isFinite,
                  abs(node.x) <= maxCoordLimit, abs(node.y) <= maxCoordLimit
            else {
                throw BrulionCanvasSerializationError.nonFiniteGeometry(id)
            }

            let w = node.width > 0.0 ? node.width : 200.0
            let h = node.height > 0.0 ? node.height : 96.0
            let kind = normalizeNodeKind(node.kind)
            var json = "{\"id\":\"\(BrulionFFIBridge.jsonEscape(id))\",\"type\":\"\(kind)\""
            json += ",\"x\":\(formatFiniteNumber(node.x)),\"y\":\(formatFiniteNumber(node.y))"
            json += ",\"width\":\(formatFiniteNumber(w)),\"height\":\(formatFiniteNumber(h))"

            if !node.color.isEmpty {
                json += ",\"color\":\"\(BrulionFFIBridge.jsonEscape(node.color))\""
            }

            switch kind {
            case "file":
                let rawFile = !node.file.isEmpty ? node.file : (!node.label.isEmpty ? node.label : node.text)
                guard let safePath = BrulionVaultPathValidator.normalizeRelativePath(rawFile) else {
                    throw BrulionCanvasSerializationError.invalidFilePath(id)
                }
                json += ",\"file\":\"\(BrulionFFIBridge.jsonEscape(safePath))\""
            case "link":
                let rawUrl = !node.url.isEmpty ? node.url : (!node.label.isEmpty ? node.label : node.text)
                let trimmedUrl = rawUrl.trimmingCharacters(in: .whitespacesAndNewlines)
                guard isSafeCanvasUrl(trimmedUrl) else {
                    throw BrulionCanvasSerializationError.unsafeLinkUrl(id)
                }
                json += ",\"url\":\"\(BrulionFFIBridge.jsonEscape(trimmedUrl))\""
            case "group":
                let groupLabel = !node.label.isEmpty ? node.label : node.text
                if !groupLabel.isEmpty {
                    json += ",\"label\":\"\(BrulionFFIBridge.jsonEscape(groupLabel))\""
                }
            default:
                let nodeText = !node.text.isEmpty ? node.text : node.label
                json += ",\"text\":\"\(BrulionFFIBridge.jsonEscape(nodeText))\""
            }
            json += "}"
            nodeParts.append(json)
        }

        var edgeParts: [String] = []
        edgeParts.reserveCapacity(doc.edges.count)
        var edgeSeq = 0
        for edge in doc.edges {
            guard nodeIds.contains(edge.fromNode), nodeIds.contains(edge.toNode) else {
                continue
            }
            edgeSeq += 1
            let eid = edge.id.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                ? "edge-\(edgeSeq)"
                : edge.id
            var eJson = "{\"id\":\"\(BrulionFFIBridge.jsonEscape(eid))\""
            eJson += ",\"fromNode\":\"\(BrulionFFIBridge.jsonEscape(edge.fromNode))\""
            eJson += ",\"toNode\":\"\(BrulionFFIBridge.jsonEscape(edge.toNode))\""
            if !edge.label.isEmpty {
                eJson += ",\"label\":\"\(BrulionFFIBridge.jsonEscape(edge.label))\""
            }
            eJson += "}"
            edgeParts.append(eJson)
        }

        return "{\"nodes\":[\(nodeParts.joined(separator: ","))],\"edges\":[\(edgeParts.joined(separator: ","))]}"
    }

    public static func hitTestNode(
        doc: CanvasDocumentData?,
        viewport: BrulionViewportState,
        screenPoint: CGPoint
    ) -> CanvasNodeItem? {
        guard let doc, !doc.nodes.isEmpty,
              Double(screenPoint.x).isFinite, Double(screenPoint.y).isFinite
        else {
            return nil
        }
        let world = viewport.screenToWorld(screenPoint)
        let wx = Double(world.x)
        let wy = Double(world.y)
        for node in doc.nodes.reversed() {
            let w = node.width > 0.0 ? node.width : 200.0
            let h = node.height > 0.0 ? node.height : 96.0
            if wx >= node.x && wx <= node.x + w && wy >= node.y && wy <= node.y + h {
                return node
            }
        }
        return nil
    }

    public static func computeGraphLayout(
        graph: GraphDataModel,
        centerX: Double = 280.0,
        centerY: Double = 180.0,
        radius: Double = 140.0
    ) -> [BrulionGraphLayoutNode] {
        let nodes = graph.nodes
        guard !nodes.isEmpty else { return [] }
        if nodes.count == 1 {
            let only = nodes[0]
            return [BrulionGraphLayoutNode(id: only.id, title: only.title, degree: only.degree, x: centerX, y: centerY)]
        }
        let step = 2.0 * Double.pi / Double(nodes.count)
        let scaledRadius = max(radius, Double(nodes.count) * 22.0)
        return nodes.enumerated().map { idx, node in
            let angle = -Double.pi / 2.0 + Double(idx) * step
            let x = centerX + cos(angle) * scaledRadius
            let y = centerY + sin(angle) * scaledRadius
            return BrulionGraphLayoutNode(id: node.id, title: node.title, degree: node.degree, x: x, y: y)
        }
    }

    public static func hitTestGraphNode(
        nodes: [BrulionGraphLayoutNode],
        viewport: BrulionViewportState,
        screenPoint: CGPoint,
        hitRadiusScreen: Double = 32.0
    ) -> BrulionGraphLayoutNode? {
        guard !nodes.isEmpty,
              Double(screenPoint.x).isFinite, Double(screenPoint.y).isFinite
        else {
            return nil
        }
        let sx = Double(screenPoint.x)
        let sy = Double(screenPoint.y)
        var best: BrulionGraphLayoutNode?
        var bestDist2 = hitRadiusScreen * hitRadiusScreen
        for node in nodes {
            let pt = viewport.worldToScreen(x: node.x, y: node.y)
            let dx = sx - Double(pt.x)
            let dy = sy - Double(pt.y)
            let dist2 = dx * dx + dy * dy
            if dist2 <= bestDist2 {
                bestDist2 = dist2
                best = node
            }
        }
        return best
    }
}

// MARK: - 2. Bounded Declarative Extension ViewTree Model & Decoder

public enum BrulionViewTreeNodeKind: String, CaseIterable, Sendable, Equatable {
    case column
    case row
    case card
    case grid
    case heading
    case text
    case button
    case input
    case toggle
    case list
    case badge
    case divider
    case link
    case open
    case check
    case stats
    case empty
    case progress
    case markdown
    case unknown
}

public struct BrulionViewTreeNode: Identifiable, Sendable, Equatable {
    public let id: String
    public let kind: BrulionViewTreeNodeKind
    public let text: String
    public let title: String
    public let value: String
    public let placeholder: String
    public let tone: String
    public let isChecked: Bool
    public let numericValue: Double
    public let numericMax: Double
    public let actionId: String
    public let target: String
    public let argsJson: String
    public let extId: String
    public let depth: Int
    public let children: [BrulionViewTreeNode]

    public init(
        id: String,
        kind: BrulionViewTreeNodeKind,
        text: String = "",
        title: String = "",
        value: String = "",
        placeholder: String = "",
        tone: String = "",
        isChecked: Bool = false,
        numericValue: Double = 0.0,
        numericMax: Double = 1.0,
        actionId: String = "",
        target: String = "",
        argsJson: String = "{}",
        extId: String = "",
        depth: Int = 0,
        children: [BrulionViewTreeNode] = []
    ) {
        self.id = id
        self.kind = kind
        self.text = text
        self.title = title
        self.value = value
        self.placeholder = placeholder
        self.tone = tone
        self.isChecked = isChecked
        self.numericValue = numericValue
        self.numericMax = numericMax
        self.actionId = actionId
        self.target = target
        self.argsJson = argsJson
        self.extId = extId
        self.depth = depth
        self.children = children
    }

    public var isButton: Bool { kind == .button || kind == .open }
    public var isLink: Bool { kind == .link }
    public var isToggle: Bool { kind == .toggle || kind == .check }
    public var isInput: Bool { kind == .input }
    public var isHeading: Bool { kind == .heading }

    public var displayLabel: String {
        switch kind {
        case .divider:
            return "────────────────"
        case .badge:
            return value.isEmpty ? text : "\(text): \(value)"
        case .progress:
            let lbl = title.isEmpty ? text : title
            return "\(lbl) (\(BrulionCanvasHelpers.formatFiniteNumber(numericValue))/\(BrulionCanvasHelpers.formatFiniteNumber(numericMax)))"
        case .heading:
            return !text.isEmpty ? text : title
        case .empty:
            return title.isEmpty ? text : "\(title) — \(text)"
        case .card:
            return !title.isEmpty ? title : text
        case .button, .open, .link:
            if !text.isEmpty { return text }
            if !title.isEmpty { return title }
            return target
        case .toggle, .check:
            return !text.isEmpty ? text : title
        case .input:
            if !title.isEmpty { return title }
            if !text.isEmpty { return text }
            return placeholder
        default:
            if !text.isEmpty { return text }
            if !title.isEmpty { return title }
            return value
        }
    }
}

public struct BrulionViewTreeDecodeResult: Sendable, Equatable {
    public let isOk: Bool
    public let extId: String
    public let viewId: String
    public let title: String
    public let root: BrulionViewTreeNode?
    public let flatNodes: [BrulionViewTreeNode]
    public let errorCode: String
    public let errorMessage: String

    public init(
        isOk: Bool,
        extId: String,
        viewId: String,
        title: String,
        root: BrulionViewTreeNode?,
        flatNodes: [BrulionViewTreeNode],
        errorCode: String,
        errorMessage: String
    ) {
        self.isOk = isOk
        self.extId = extId
        self.viewId = viewId
        self.title = title
        self.root = root
        self.flatNodes = flatNodes
        self.errorCode = errorCode
        self.errorMessage = errorMessage
    }
}

/// Bounded recursive ViewTree decoder enforcing strict depth, node count, child count, and link-safety caps.
public enum BrulionViewTreeDecoder {
    public static let maxDepth: Int = 16
    public static let maxNodes: Int = 512
    public static let maxChildrenPerNode: Int = 128

    private enum LimitError: Error {
        case limit(code: String, message: String)
        case malformed(String)
    }

    public static func decode(
        _ json: String,
        defaultExtId: String = "",
        defaultViewId: String = ""
    ) -> BrulionViewTreeDecodeResult {
        let trimmed = json.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            return fail(code: "view_tree_empty", message: "Extension view payload is empty.", extId: defaultExtId, viewId: defaultViewId)
        }

        // Guard against pathological JSON nesting before JSONSerialization parses it.
        if exceedsRawBraceDepth(trimmed, limit: 64) {
            return fail(
                code: "view_tree_max_depth_exceeded",
                message: "Extension ViewTree exceeds maximum nesting depth (\(maxDepth)).",
                extId: defaultExtId,
                viewId: defaultViewId
            )
        }

        guard let parsed = BrulionJsonCodec.parseObject(trimmed) else {
            return fail(
                code: "view_tree_malformed_json",
                message: "Malformed extension ViewTree JSON.",
                extId: defaultExtId,
                viewId: defaultViewId
            )
        }

        let rootObj = unwrapEnvelope(parsed)
        if let errCode = extractBoundaryErrorCode(rootObj) {
            let errMsg = BrulionJsonCodec.stringValue(rootObj, keys: ["error_message", "message", "error"])
            return fail(
                code: errCode,
                message: errMsg.isEmpty ? errCode : errMsg,
                extId: defaultExtId,
                viewId: defaultViewId
            )
        }

        // Blood `ExtensionViewResult` shape: { ext_id, view_id, title, stats, rows }
        if rootObj["type"] == nil && rootObj["kind"] == nil
            && (rootObj["stats"] != nil || rootObj["rows"] != nil)
        {
            return decodeBloodExtensionViewResult(rootObj, defaultExtId: defaultExtId, defaultViewId: defaultViewId)
        }

        let extIdRaw = BrulionJsonCodec.stringValue(rootObj, keys: ["ext_id", "extId"])
        let extId = extIdRaw.isEmpty ? defaultExtId : extIdRaw
        let viewIdRaw = BrulionJsonCodec.stringValue(rootObj, keys: ["view_id", "viewId"])
        let viewId = viewIdRaw.isEmpty ? defaultViewId : viewIdRaw
        let docTitle = BrulionJsonCodec.stringValue(rootObj, keys: ["title"])

        var treeObj = rootObj
        if treeObj["type"] == nil && treeObj["kind"] == nil {
            if let nested = treeObj["tree"] as? [String: Any] {
                treeObj = nested
            } else if let nested = treeObj["view"] as? [String: Any] {
                treeObj = nested
            }
        }

        do {
            var counter = 0
            var flat: [BrulionViewTreeNode] = []
            let rootNode = try parseNode(treeObj, extId: extId, depth: 0, counter: &counter, flat: &flat)
            let resolvedTitle: String
            if !docTitle.isEmpty {
                resolvedTitle = docTitle
            } else if rootNode.isHeading {
                resolvedTitle = rootNode.displayLabel
            } else {
                resolvedTitle = viewId
            }
            return BrulionViewTreeDecodeResult(
                isOk: true,
                extId: extId,
                viewId: viewId,
                title: resolvedTitle,
                root: rootNode,
                flatNodes: flat,
                errorCode: "",
                errorMessage: ""
            )
        } catch LimitError.limit(let code, let msg) {
            return fail(code: code, message: msg, extId: extId, viewId: viewId)
        } catch LimitError.malformed(let msg) {
            return fail(code: "view_tree_malformed_json", message: msg, extId: extId, viewId: viewId)
        } catch {
            return fail(code: "view_tree_malformed_json", message: error.localizedDescription, extId: extId, viewId: viewId)
        }
    }

    public static func isSafeExtensionLink(_ target: String) -> Bool {
        let trimmed = target.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return false }
        for scalar in trimmed.unicodeScalars {
            if scalar.value < 0x20 || scalar.value == 0x7f {
                return false
            }
        }
        if trimmed.contains(":") {
            let lower = trimmed.lowercased()
            return BrulionCanvasHelpers.isSafeCanvasUrl(trimmed)
                && (lower.hasPrefix("https://") || lower.hasPrefix("http://") || lower.hasPrefix("mailto:"))
        }
        return BrulionVaultPathValidator.normalizeRelativePath(trimmed) != nil
    }

    private static func decodeBloodExtensionViewResult(
        _ root: [String: Any],
        defaultExtId: String,
        defaultViewId: String
    ) -> BrulionViewTreeDecodeResult {
        let extIdRaw = BrulionJsonCodec.stringValue(root, keys: ["ext_id", "extId"])
        let extId = extIdRaw.isEmpty ? defaultExtId : extIdRaw
        let viewIdRaw = BrulionJsonCodec.stringValue(root, keys: ["view_id", "viewId"])
        let viewId = viewIdRaw.isEmpty ? defaultViewId : viewIdRaw
        let titleRaw = BrulionJsonCodec.stringValue(root, keys: ["title"])
        let title = titleRaw.isEmpty ? viewId : titleRaw

        var counter = 0
        var flat: [BrulionViewTreeNode] = []
        var children: [BrulionViewTreeNode] = []

        counter += 1
        let heading = BrulionViewTreeNode(
            id: "vt-\(counter)",
            kind: .heading,
            text: title,
            title: title,
            extId: extId,
            depth: 1
        )
        children.append(heading)
        flat.append(heading)

        if let statsArr = root["stats"] as? [Any] {
            var statChildren: [BrulionViewTreeNode] = []
            for item in statsArr {
                if counter >= maxNodes { break }
                guard let sObj = item as? [String: Any] else { continue }
                let label = BrulionJsonCodec.stringValue(sObj, keys: ["label"])
                let value = BrulionJsonCodec.stringValue(sObj, keys: ["value"])
                counter += 1
                let badge = BrulionViewTreeNode(
                    id: "vt-\(counter)",
                    kind: .badge,
                    text: label,
                    title: label,
                    value: value,
                    tone: "accent",
                    extId: extId,
                    depth: 2
                )
                statChildren.append(badge)
                flat.append(badge)
            }
            if !statChildren.isEmpty {
                counter += 1
                children.append(
                    BrulionViewTreeNode(
                        id: "vt-\(counter)",
                        kind: .row,
                        title: "Stats",
                        extId: extId,
                        depth: 1,
                        children: statChildren
                    )
                )
            }
        }

        if let rowsArr = root["rows"] as? [Any] {
            var rowChildren: [BrulionViewTreeNode] = []
            for item in rowsArr {
                if counter >= maxNodes { break }
                let text: String
                if let s = item as? String {
                    text = s
                } else {
                    continue
                }
                guard !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { continue }
                counter += 1
                let rowNode = BrulionViewTreeNode(
                    id: "vt-\(counter)",
                    kind: .text,
                    text: text,
                    extId: extId,
                    depth: 2
                )
                rowChildren.append(rowNode)
                flat.append(rowNode)
            }
            if !rowChildren.isEmpty {
                counter += 1
                children.append(
                    BrulionViewTreeNode(
                        id: "vt-\(counter)",
                        kind: .list,
                        title: "Items",
                        extId: extId,
                        depth: 1,
                        children: rowChildren
                    )
                )
            }
        }

        if children.count == 1 {
            counter += 1
            let emptyNode = BrulionViewTreeNode(
                id: "vt-\(counter)",
                kind: .empty,
                text: "No items reported by this extension view.",
                title: title,
                extId: extId,
                depth: 1
            )
            children.append(emptyNode)
            flat.append(emptyNode)
        }

        let rootNode = BrulionViewTreeNode(
            id: "vt-root",
            kind: .column,
            title: title,
            extId: extId,
            depth: 0,
            children: children
        )
        return BrulionViewTreeDecodeResult(
            isOk: true,
            extId: extId,
            viewId: viewId,
            title: title,
            root: rootNode,
            flatNodes: flat,
            errorCode: "",
            errorMessage: ""
        )
    }

    private static func parseNode(
        _ obj: [String: Any],
        extId: String,
        depth: Int,
        counter: inout Int,
        flat: inout [BrulionViewTreeNode]
    ) throws -> BrulionViewTreeNode {
        if depth > maxDepth {
            throw LimitError.limit(
                code: "view_tree_max_depth_exceeded",
                message: "Extension ViewTree exceeds maximum nesting depth (\(maxDepth))."
            )
        }
        if counter >= maxNodes {
            throw LimitError.limit(
                code: "view_tree_max_nodes_exceeded",
                message: "Extension ViewTree exceeds maximum node count (\(maxNodes))."
            )
        }

        counter += 1
        let rawType = BrulionJsonCodec.stringValue(obj, keys: ["type", "kind"])
        let kind = parseKind(rawType)
        let rawId = BrulionJsonCodec.stringValue(obj, keys: ["id"])
        let id = rawId.isEmpty ? "vt-\(counter)" : rawId
        let text = BrulionJsonCodec.stringValue(obj, keys: ["text", "label", "content"])
        let title = BrulionJsonCodec.stringValue(obj, keys: ["title"])
        let value = BrulionJsonCodec.stringValue(obj, keys: ["value"])
        let placeholder = BrulionJsonCodec.stringValue(obj, keys: ["placeholder"])
        let tone = BrulionJsonCodec.stringValue(obj, keys: ["tone"])
        let isChecked = BrulionJsonCodec.boolValue(obj, keys: ["checked", "value", "enabled"]) ?? false
        let numVal = BrulionJsonCodec.doubleValue(obj, keys: ["value"]) ?? 0.0
        let rawMax = BrulionJsonCodec.doubleValue(obj, keys: ["max"]) ?? 1.0
        let numMax = rawMax > 0.0 && rawMax.isFinite ? rawMax : 1.0
        let actionId = BrulionJsonCodec.stringValue(obj, keys: ["action", "command", "onClick", "actionId"])
        let target = BrulionJsonCodec.stringValue(obj, keys: ["target", "href", "page", "view", "url"])
        let argsJson: String
        if let argsObj = obj["args"], !(argsObj is NSNull) {
            if let s = argsObj as? String {
                argsJson = s
            } else if JSONSerialization.isValidJSONObject(argsObj),
                      let data = try? JSONSerialization.data(withJSONObject: argsObj),
                      let encoded = String(data: data, encoding: .utf8)
            {
                argsJson = encoded
            } else {
                argsJson = "{}"
            }
        } else {
            argsJson = "{}"
        }

        if kind == .link && !target.isEmpty && !isSafeExtensionLink(target) {
            throw LimitError.limit(
                code: "view_tree_unsafe_link",
                message: "Extension ViewTree link target '\(target)' is blocked by security policy."
            )
        }

        let isContainer = kind == .column || kind == .row || kind == .grid || kind == .list
        let emitSelf = !isContainer || !title.isEmpty || !text.isEmpty
        let selfSlot = emitSelf ? flat.count : -1
        if emitSelf {
            flat.append(BrulionViewTreeNode(id: id, kind: kind, extId: extId, depth: depth))
        }

        var children: [BrulionViewTreeNode] = []
        if let kids = obj["children"] as? [Any] {
            if kids.count > maxChildrenPerNode {
                throw LimitError.limit(
                    code: "view_tree_max_children_exceeded",
                    message: "Extension ViewTree node '\(id)' exceeds maximum child count (\(maxChildrenPerNode))."
                )
            }
            for childAny in kids {
                guard let childObj = childAny as? [String: Any] else {
                    throw LimitError.malformed("ViewTree child must be a JSON object.")
                }
                let child = try parseNode(childObj, extId: extId, depth: depth + 1, counter: &counter, flat: &flat)
                children.append(child)
            }
        } else if let items = obj["items"] as? [Any] {
            if items.count > maxChildrenPerNode {
                throw LimitError.limit(
                    code: "view_tree_max_children_exceeded",
                    message: "Extension ViewTree node '\(id)' exceeds maximum item count (\(maxChildrenPerNode))."
                )
            }
            for itemAny in items {
                if let itemObj = itemAny as? [String: Any] {
                    let child = try parseNode(itemObj, extId: extId, depth: depth + 1, counter: &counter, flat: &flat)
                    children.append(child)
                } else if let s = itemAny as? String {
                    if counter >= maxNodes {
                        throw LimitError.limit(
                            code: "view_tree_max_nodes_exceeded",
                            message: "Extension ViewTree exceeds maximum node count (\(maxNodes))."
                        )
                    }
                    counter += 1
                    let txtNode = BrulionViewTreeNode(
                        id: "vt-\(counter)",
                        kind: .text,
                        text: s,
                        extId: extId,
                        depth: depth + 1
                    )
                    children.append(txtNode)
                    flat.append(txtNode)
                }
            }
        }

        let node = BrulionViewTreeNode(
            id: id,
            kind: kind,
            text: text,
            title: title,
            value: value,
            placeholder: placeholder,
            tone: tone,
            isChecked: isChecked,
            numericValue: numVal.isFinite ? numVal : 0.0,
            numericMax: numMax,
            actionId: actionId,
            target: target,
            argsJson: argsJson,
            extId: extId,
            depth: depth,
            children: children
        )
        if selfSlot >= 0 {
            flat[selfSlot] = node
        }
        return node
    }

    private static func parseKind(_ raw: String) -> BrulionViewTreeNodeKind {
        switch raw.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() {
        case "column", "col": return .column
        case "row": return .row
        case "card": return .card
        case "grid": return .grid
        case "heading": return .heading
        case "text": return .text
        case "button": return .button
        case "input": return .input
        case "toggle": return .toggle
        case "list": return .list
        case "badge": return .badge
        case "divider": return .divider
        case "link": return .link
        case "open": return .open
        case "check": return .check
        case "stats": return .stats
        case "empty": return .empty
        case "progress": return .progress
        case "markdown": return .markdown
        default: return .unknown
        }
    }

    private static func unwrapEnvelope(_ obj: [String: Any]) -> [String: Any] {
        var cur = obj
        for _ in 0..<4 {
            if let rj = cur["result_json"] as? String,
               !rj.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
               let inner = BrulionJsonCodec.parseObject(rj)
            {
                cur = inner
                continue
            }
            if let res = cur["result"] as? [String: Any] {
                cur = res
                continue
            }
            break
        }
        return cur
    }

    private static func extractBoundaryErrorCode(_ obj: [String: Any]) -> String? {
        if let ok = BrulionJsonCodec.boolValue(obj, keys: ["ok"]), !ok {
            let code = BrulionJsonCodec.stringValue(obj, keys: ["error_code", "code"])
            return code.isEmpty ? "extension_error" : code
        }
        if obj["type"] == nil && obj["kind"] == nil && obj["tree"] == nil && obj["view"] == nil
            && obj["stats"] == nil && obj["rows"] == nil
        {
            let code = BrulionJsonCodec.stringValue(obj, keys: ["error_code", "code"])
            if !code.isEmpty {
                return code
            }
        }
        return nil
    }

    private static func exceedsRawBraceDepth(_ json: String, limit: Int) -> Bool {
        var depth = 0
        var inString = false
        var escaped = false
        for byte in json.utf8 {
            if inString {
                if escaped {
                    escaped = false
                } else if byte == 0x5c { // '\'
                    escaped = true
                } else if byte == 0x22 { // '"'
                    inString = false
                }
                continue
            }
            if byte == 0x22 {
                inString = true
            } else if byte == 0x7b || byte == 0x5b { // '{' or '['
                depth += 1
                if depth > limit {
                    return true
                }
            } else if byte == 0x7d || byte == 0x5d { // '}' or ']'
                depth = max(0, depth - 1)
            }
        }
        return false
    }

    private static func fail(code: String, message: String, extId: String, viewId: String) -> BrulionViewTreeDecodeResult {
        BrulionViewTreeDecodeResult(
            isOk: false,
            extId: extId,
            viewId: viewId,
            title: "",
            root: nil,
            flatNodes: [],
            errorCode: code,
            errorMessage: message
        )
    }
}

// MARK: - 3. Excalidraw-Compatible Vector DrawingBoard Model

public enum BrulionDrawingTool: String, CaseIterable, Identifiable, Sendable, Equatable {
    case select
    case pen
    case rect
    case ellipse
    case arrow
    case text

    public var id: String { rawValue }

    public var systemImage: String {
        switch self {
        case .select: return "cursorarrow"
        case .pen: return "scribble"
        case .rect: return "rectangle"
        case .ellipse: return "circle"
        case .arrow: return "arrow.up.right"
        case .text: return "textformat"
        }
    }
}

public enum BrulionDrawingElementKind: String, CaseIterable, Sendable, Equatable {
    case freedraw
    case rectangle
    case ellipse
    case diamond
    case line
    case arrow
    case text

    public var wireName: String { rawValue }

    public static func parse(_ raw: String) -> BrulionDrawingElementKind? {
        switch raw.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() {
        case "freedraw": return .freedraw
        case "rectangle": return .rectangle
        case "ellipse": return .ellipse
        case "diamond": return .diamond
        case "line": return .line
        case "arrow": return .arrow
        case "text": return .text
        default: return nil
        }
    }
}

public struct BrulionDrawingPoint: Sendable, Equatable {
    public let x: Double
    public let y: Double
    public let pressure: Double

    public init(x: Double, y: Double, pressure: Double = 0.5) {
        self.x = x
        self.y = y
        self.pressure = pressure
    }
}

public struct BrulionDrawingElement: Identifiable, Sendable, Equatable {
    public let id: String
    public let kind: BrulionDrawingElementKind
    public var x: Double
    public var y: Double
    public var width: Double
    public var height: Double
    public var points: [BrulionDrawingPoint]
    public var strokeColor: String
    public var backgroundColor: String
    public var strokeWidth: Double
    public var opacity: Int
    public var text: String
    public var angle: Double

    public init(
        id: String,
        kind: BrulionDrawingElementKind,
        x: Double,
        y: Double,
        width: Double,
        height: Double,
        points: [BrulionDrawingPoint] = [],
        strokeColor: String = "#ff7a66",
        backgroundColor: String = "transparent",
        strokeWidth: Double = 2.0,
        opacity: Int = 100,
        text: String = "",
        angle: Double = 0.0
    ) {
        self.id = id
        self.kind = kind
        self.x = x
        self.y = y
        self.width = width
        self.height = height
        self.points = points
        self.strokeColor = strokeColor
        self.backgroundColor = backgroundColor
        self.strokeWidth = strokeWidth
        self.opacity = opacity
        self.text = text
        self.angle = angle
    }

    public func hitTest(point: CGPoint, tolerance: Double = 8.0) -> Bool {
        let px = Double(point.x)
        let py = Double(point.y)
        guard px.isFinite, py.isFinite else { return false }

        if (kind == .freedraw || kind == .line || kind == .arrow) && !points.isEmpty {
            var minX = Double.infinity
            var minY = Double.infinity
            var maxX = -Double.infinity
            var maxY = -Double.infinity
            for pt in points {
                let wx = x + pt.x
                let wy = y + pt.y
                if wx < minX { minX = wx }
                if wy < minY { minY = wy }
                if wx > maxX { maxX = wx }
                if wy > maxY { maxY = wy }
            }
            return px >= minX - tolerance && px <= maxX + tolerance
                && py >= minY - tolerance && py <= maxY + tolerance
        }

        let minX = x - tolerance
        let minY = y - tolerance
        let maxX = x + max(width, 24.0) + tolerance
        let maxY = y + max(height, 20.0) + tolerance
        return px >= minX && px <= maxX && py >= minY && py <= maxY
    }
}

public enum BrulionDrawingPalette {
    public static let nocny2StrokeHexes: [String] = [
        "#ededf0", "#ff7a66", "#86b7ff", "#7fd1a8", "#f2b33d", "#b9a2ff",
    ]
    public static let papier2StrokeHexes: [String] = [
        "#1f2430", "#b8461c", "#2a5fc0", "#1b7046", "#7d5000", "#5f3fc9",
    ]
    public static let fillHexes: [String] = [
        "transparent", "#141417", "#2a1715", "#122433", "#142b1d", "#f0f2f5",
    ]

    public static func parseHexUInt32(_ hex: String) -> UInt32? {
        let trimmed = hex.trimmingCharacters(in: .whitespacesAndNewlines)
        guard trimmed.hasPrefix("#") else { return nil }
        let body = String(trimmed.dropFirst())
        if body.count == 6, let val = UInt32(body, radix: 16) {
            return val
        }
        if body.count == 3 {
            let chars = Array(body)
            let expanded = "\(chars[0])\(chars[0])\(chars[1])\(chars[1])\(chars[2])\(chars[2])"
            return UInt32(expanded, radix: 16)
        }
        return nil
    }
}

/// Excalidraw-compatible vector drawing document with bounded undo/redo history,
/// `.drawing.json` v1 persistence, and Excalidraw v2 JSON round-trip (including Polish UTF-8).
public struct BrulionDrawingDocument: Sendable, Equatable {
    public static let maxUndoHistory: Int = 100
    public static let maxCoordinateLimit: Double = 1_000_000.0
    public static let maxStrokeWidth: Double = 200.0

    public private(set) var elements: [BrulionDrawingElement] = []
    private var undoStack: [[BrulionDrawingElement]] = []
    private var redoStack: [[BrulionDrawingElement]] = []
    private var nextSeq: Int = 1

    public var activeTool: BrulionDrawingTool = .pen
    public var strokeColor: String = "#ff7a66"
    public var fillColor: String = "transparent"
    public var strokeWidth: Double = 3.0
    public var backgroundHex: String = "#141417"
    public private(set) var selectedElementId: String?
    public private(set) var isDirty: Bool = false

    public init(backgroundHex: String = "#141417") {
        self.backgroundHex = backgroundHex
    }

    public var canUndo: Bool { !undoStack.isEmpty }
    public var canRedo: Bool { !redoStack.isEmpty }

    public var selectedElement: BrulionDrawingElement? {
        guard let selectedElementId else { return nil }
        return elements.first { $0.id == selectedElementId }
    }

    public mutating func markClean() {
        isDirty = false
    }

    /// Full wipe used by App Lock scrubbing (zero history retained).
    public mutating func reset(backgroundHex: String = "#141417") {
        elements = []
        undoStack = []
        redoStack = []
        nextSeq = 1
        selectedElementId = nil
        self.backgroundHex = backgroundHex.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            ? "#141417"
            : backgroundHex
        isDirty = false
    }

    public mutating func clearWithUndo() {
        guard !elements.isEmpty else { return }
        pushUndoSnapshot()
        elements = []
        selectedElementId = nil
        isDirty = true
    }

    @discardableResult
    public mutating func addFreehandStroke(points: [CGPoint]) -> BrulionDrawingElement? {
        guard !points.isEmpty else { return nil }
        var minX = Double.infinity
        var minY = Double.infinity
        var maxX = -Double.infinity
        var maxY = -Double.infinity
        for pt in points {
            let px = Double(pt.x)
            let py = Double(pt.y)
            guard px.isFinite, py.isFinite,
                  abs(px) <= Self.maxCoordinateLimit, abs(py) <= Self.maxCoordinateLimit
            else {
                return nil
            }
            if px < minX { minX = px }
            if py < minY { minY = py }
            if px > maxX { maxX = px }
            if py > maxY { maxY = py }
        }
        guard (maxX - minX) <= Self.maxCoordinateLimit, (maxY - minY) <= Self.maxCoordinateLimit else {
            return nil
        }

        pushUndoSnapshot()
        let rel = points.map { pt in
            BrulionDrawingPoint(x: Double(pt.x) - minX, y: Double(pt.y) - minY, pressure: 0.5)
        }
        let el = BrulionDrawingElement(
            id: nextId(prefix: "stroke"),
            kind: .freedraw,
            x: minX,
            y: minY,
            width: max(0.0, maxX - minX),
            height: max(0.0, maxY - minY),
            points: rel,
            strokeColor: strokeColor,
            backgroundColor: "transparent",
            strokeWidth: Self.sanitizeStrokeWidth(strokeWidth)
        )
        elements.append(el)
        selectedElementId = el.id
        isDirty = true
        return el
    }

    @discardableResult
    public mutating func addRect(x: Double, y: Double, width: Double, height: Double) -> BrulionDrawingElement? {
        addBoxShape(kind: .rectangle, prefix: "rect", x: x, y: y, width: width, height: height)
    }

    @discardableResult
    public mutating func addEllipse(x: Double, y: Double, width: Double, height: Double) -> BrulionDrawingElement? {
        addBoxShape(kind: .ellipse, prefix: "ellipse", x: x, y: y, width: width, height: height)
    }

    @discardableResult
    public mutating func addDiamond(x: Double, y: Double, width: Double, height: Double) -> BrulionDrawingElement? {
        addBoxShape(kind: .diamond, prefix: "diamond", x: x, y: y, width: width, height: height)
    }

    @discardableResult
    public mutating func addArrow(x1: Double, y1: Double, x2: Double, y2: Double) -> BrulionDrawingElement? {
        guard x1.isFinite, y1.isFinite, x2.isFinite, y2.isFinite,
              abs(x1) <= Self.maxCoordinateLimit, abs(y1) <= Self.maxCoordinateLimit,
              abs(x2) <= Self.maxCoordinateLimit, abs(y2) <= Self.maxCoordinateLimit
        else {
            return nil
        }
        pushUndoSnapshot()
        let minX = min(x1, x2)
        let minY = min(y1, y2)
        let el = BrulionDrawingElement(
            id: nextId(prefix: "arrow"),
            kind: .arrow,
            x: minX,
            y: minY,
            width: abs(x2 - x1),
            height: abs(y2 - y1),
            points: [
                BrulionDrawingPoint(x: x1 - minX, y: y1 - minY, pressure: 0.5),
                BrulionDrawingPoint(x: x2 - minX, y: y2 - minY, pressure: 0.5),
            ],
            strokeColor: strokeColor,
            backgroundColor: fillColor,
            strokeWidth: Self.sanitizeStrokeWidth(strokeWidth)
        )
        elements.append(el)
        selectedElementId = el.id
        isDirty = true
        return el
    }

    @discardableResult
    public mutating func addText(x: Double, y: Double, text: String) -> BrulionDrawingElement? {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty,
              x.isFinite, y.isFinite,
              abs(x) <= Self.maxCoordinateLimit, abs(y) <= Self.maxCoordinateLimit
        else {
            return nil
        }
        pushUndoSnapshot()
        let estWidth = max(48.0, Double(trimmed.count) * 9.0)
        let el = BrulionDrawingElement(
            id: nextId(prefix: "text"),
            kind: .text,
            x: x,
            y: y,
            width: estWidth,
            height: 24.0,
            points: [],
            strokeColor: strokeColor,
            backgroundColor: "transparent",
            strokeWidth: Self.sanitizeStrokeWidth(strokeWidth),
            opacity: 100,
            text: trimmed
        )
        elements.append(el)
        selectedElementId = el.id
        isDirty = true
        return el
    }

    @discardableResult
    public mutating func selectElement(at point: CGPoint) -> BrulionDrawingElement? {
        for el in elements.reversed() {
            if el.hitTest(point: point) {
                selectedElementId = el.id
                return el
            }
        }
        selectedElementId = nil
        return nil
    }

    @discardableResult
    public mutating func selectElement(id: String?) -> Bool {
        guard let id, !id.isEmpty else {
            selectedElementId = nil
            return false
        }
        let exists = elements.contains { $0.id == id }
        selectedElementId = exists ? id : nil
        return exists
    }

    @discardableResult
    public mutating func moveSelected(dx: Double, dy: Double) -> Bool {
        guard let selId = selectedElementId,
              dx.isFinite, dy.isFinite,
              let idx = elements.firstIndex(where: { $0.id == selId })
        else {
            return false
        }
        let nextX = elements[idx].x + dx
        let nextY = elements[idx].y + dy
        guard abs(nextX) <= Self.maxCoordinateLimit, abs(nextY) <= Self.maxCoordinateLimit else {
            return false
        }
        pushUndoSnapshot()
        elements[idx].x = nextX
        elements[idx].y = nextY
        isDirty = true
        return true
    }

    @discardableResult
    public mutating func deleteSelected() -> Bool {
        guard let selId = selectedElementId,
              let idx = elements.firstIndex(where: { $0.id == selId })
        else {
            return false
        }
        pushUndoSnapshot()
        elements.remove(at: idx)
        selectedElementId = nil
        isDirty = true
        return true
    }

    @discardableResult
    public mutating func undo() -> Bool {
        guard let prev = undoStack.popLast() else { return false }
        redoStack.append(elements)
        elements = prev
        if let sel = selectedElementId, !elements.contains(where: { $0.id == sel }) {
            selectedElementId = nil
        }
        isDirty = true
        return true
    }

    @discardableResult
    public mutating func redo() -> Bool {
        guard let next = redoStack.popLast() else { return false }
        undoStack.append(elements)
        elements = next
        if let sel = selectedElementId, !elements.contains(where: { $0.id == sel }) {
            selectedElementId = nil
        }
        isDirty = true
        return true
    }

    /// Canonical Brulion `.drawing.json` v1 matching Blood `brulion_canvas::drawing.blood`.
    public func serializeBrulionDrawingJson() -> String {
        let items = elements.map { serializeElement($0, excalidrawV2: false) }.joined(separator: ",")
        return "{\"version\":1,\"background\":\"\(BrulionFFIBridge.jsonEscape(backgroundHex))\",\"elements\":[\(items)]}"
    }

    /// Excalidraw v2 JSON preserving full Polish UTF-8 (`ąćęłńóśźż`).
    public func serializeExcalidrawJson() -> String {
        let items = elements.map { serializeElement($0, excalidrawV2: true) }.joined(separator: ",")
        return "{\"type\":\"excalidraw\",\"version\":2,\"source\":\"brulion-apple-swiftui\",\"elements\":[\(items)],\"appState\":{\"viewBackgroundColor\":\"\(BrulionFFIBridge.jsonEscape(backgroundHex))\"}}"
    }

    /// Loads either Brulion `.drawing.json` v1 (camelCase or Blood snake_case `drawing.read`)
    /// OR Excalidraw v2 JSON. Preserves full Polish UTF-8 and enforces Blood invariants.
    @discardableResult
    public mutating func loadFromJson(_ json: String) -> (ok: Bool, errorMessage: String?) {
        let trimmed = json.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            return (false, "Drawing JSON is empty.")
        }
        guard let root = BrulionJsonCodec.parseObject(trimmed) else {
            return (false, "Drawing JSON root must be an object.")
        }

        var bg = backgroundHex
        if let directBg = root["background"] as? String, !directBg.isEmpty {
            bg = directBg
        } else if let appState = root["appState"] as? [String: Any],
                  let vbg = appState["viewBackgroundColor"] as? String,
                  !vbg.isEmpty
        {
            bg = vbg
        }

        var loaded: [BrulionDrawingElement] = []
        if let rawElements = root["elements"] as? [Any] {
            for elemAny in rawElements {
                guard let el = elemAny as? [String: Any] else { continue }
                if BrulionJsonCodec.boolValue(el, keys: ["isDeleted", "is_deleted"]) == true {
                    continue
                }
                let typeStr = BrulionJsonCodec.stringValue(el, keys: ["type", "kind"])
                guard let kind = BrulionDrawingElementKind.parse(typeStr) else { continue }
                let rawId = BrulionJsonCodec.stringValue(el, keys: ["id"])
                let id = rawId.isEmpty ? nextId(prefix: "el") : rawId
                let x = Self.finiteOrDefault(BrulionJsonCodec.doubleValue(el, keys: ["x"]), fallback: 0.0)
                let y = Self.finiteOrDefault(BrulionJsonCodec.doubleValue(el, keys: ["y"]), fallback: 0.0)
                let w = max(0.0, Self.finiteOrDefault(BrulionJsonCodec.doubleValue(el, keys: ["width"]), fallback: 0.0))
                let h = max(0.0, Self.finiteOrDefault(BrulionJsonCodec.doubleValue(el, keys: ["height"]), fallback: 0.0))
                let sw = Self.sanitizeStrokeWidth(
                    BrulionJsonCodec.doubleValue(el, keys: ["strokeWidth", "stroke_width"]) ?? 2.0
                )
                let rawOpacity = BrulionJsonCodec.doubleValue(el, keys: ["opacity"]) ?? 100.0
                let opacity = Int(min(max(rawOpacity.isFinite ? rawOpacity : 100.0, 0.0), 100.0).rounded())
                let angle = Self.finiteOrDefault(BrulionJsonCodec.doubleValue(el, keys: ["angle"]), fallback: 0.0)
                let strokeCol = BrulionJsonCodec.stringValue(
                    el,
                    keys: ["strokeColor", "stroke_color"],
                    default: "#ededf0"
                )
                let fillCol = BrulionJsonCodec.stringValue(
                    el,
                    keys: ["backgroundColor", "background_color"],
                    default: "transparent"
                )
                let text = BrulionJsonCodec.stringValue(el, keys: ["text"])

                var pts: [BrulionDrawingPoint] = []
                if let ptsArr = el["points"] as? [Any] {
                    for pAny in ptsArr {
                        if let pair = pAny as? [Any], pair.count >= 2,
                           let px = (pair[0] as? NSNumber)?.doubleValue,
                           let py = (pair[1] as? NSNumber)?.doubleValue,
                           px.isFinite, py.isFinite
                        {
                            pts.append(BrulionDrawingPoint(x: px, y: py, pressure: 0.5))
                        } else if let pObj = pAny as? [String: Any] {
                            let px = Self.finiteOrDefault(BrulionJsonCodec.doubleValue(pObj, keys: ["x"]), fallback: 0.0)
                            let py = Self.finiteOrDefault(BrulionJsonCodec.doubleValue(pObj, keys: ["y"]), fallback: 0.0)
                            let pr = min(max(Self.finiteOrDefault(BrulionJsonCodec.doubleValue(pObj, keys: ["pressure"]), fallback: 0.5), 0.0), 1.0)
                            pts.append(BrulionDrawingPoint(x: px, y: py, pressure: pr))
                        }
                    }
                }

                if kind == .freedraw && pts.isEmpty {
                    pts.append(BrulionDrawingPoint(x: 0.0, y: 0.0, pressure: 0.5))
                } else if (kind == .line || kind == .arrow) && pts.count < 2 {
                    pts = [
                        BrulionDrawingPoint(x: 0.0, y: 0.0, pressure: 0.5),
                        BrulionDrawingPoint(x: w, y: h, pressure: 0.5),
                    ]
                }

                loaded.append(
                    BrulionDrawingElement(
                        id: id,
                        kind: kind,
                        x: x,
                        y: y,
                        width: w,
                        height: h,
                        points: pts,
                        strokeColor: strokeCol,
                        backgroundColor: fillCol,
                        strokeWidth: sw,
                        opacity: opacity,
                        text: text,
                        angle: angle
                    )
                )
            }
        }

        elements = loaded
        backgroundHex = bg
        undoStack = []
        redoStack = []
        selectedElementId = nil
        isDirty = false
        return (true, nil)
    }

    private mutating func addBoxShape(
        kind: BrulionDrawingElementKind,
        prefix: String,
        x: Double,
        y: Double,
        width: Double,
        height: Double
    ) -> BrulionDrawingElement? {
        guard x.isFinite, y.isFinite, width.isFinite, height.isFinite,
              abs(x) <= Self.maxCoordinateLimit, abs(y) <= Self.maxCoordinateLimit
        else {
            return nil
        }
        pushUndoSnapshot()
        let normX = width < 0.0 ? x + width : x
        let normY = height < 0.0 ? y + height : y
        let normW = max(4.0, min(abs(width), Self.maxCoordinateLimit))
        let normH = max(4.0, min(abs(height), Self.maxCoordinateLimit))
        let el = BrulionDrawingElement(
            id: nextId(prefix: prefix),
            kind: kind,
            x: normX,
            y: normY,
            width: normW,
            height: normH,
            points: [],
            strokeColor: strokeColor,
            backgroundColor: fillColor,
            strokeWidth: Self.sanitizeStrokeWidth(strokeWidth)
        )
        elements.append(el)
        selectedElementId = el.id
        isDirty = true
        return el
    }

    private mutating func pushUndoSnapshot() {
        if undoStack.count >= Self.maxUndoHistory {
            undoStack.removeFirst()
        }
        undoStack.append(elements)
        redoStack.removeAll()
    }

    private mutating func nextId(prefix: String) -> String {
        while true {
            let candidate = "\(prefix)-\(nextSeq)"
            nextSeq += 1
            if !elements.contains(where: { $0.id == candidate }) {
                return candidate
            }
        }
    }

    private static func sanitizeStrokeWidth(_ width: Double) -> Double {
        width.isFinite ? min(max(width, 0.5), maxStrokeWidth) : 2.0
    }

    private static func finiteOrDefault(_ value: Double?, fallback: Double) -> Double {
        guard let v = value, v.isFinite else { return fallback }
        return v
    }

    private func serializeElement(_ el: BrulionDrawingElement, excalidrawV2: Bool) -> String {
        var json = "{\"id\":\"\(BrulionFFIBridge.jsonEscape(el.id))\",\"type\":\"\(el.kind.wireName)\""
        json += ",\"x\":\(BrulionCanvasHelpers.formatFiniteNumber(el.x))"
        json += ",\"y\":\(BrulionCanvasHelpers.formatFiniteNumber(el.y))"
        json += ",\"width\":\(BrulionCanvasHelpers.formatFiniteNumber(el.width))"
        json += ",\"height\":\(BrulionCanvasHelpers.formatFiniteNumber(el.height))"
        json += ",\"strokeColor\":\"\(BrulionFFIBridge.jsonEscape(el.strokeColor))\""
        json += ",\"backgroundColor\":\"\(BrulionFFIBridge.jsonEscape(el.backgroundColor))\""
        json += ",\"strokeWidth\":\(BrulionCanvasHelpers.formatFiniteNumber(el.strokeWidth))"
        json += ",\"opacity\":\(el.opacity)"
        json += ",\"angle\":\(BrulionCanvasHelpers.formatFiniteNumber(el.angle))"
        if excalidrawV2 {
            json += ",\"isDeleted\":false"
        }
        if !el.text.isEmpty || el.kind == .text {
            json += ",\"text\":\"\(BrulionFFIBridge.jsonEscape(el.text))\""
            if excalidrawV2 {
                json += ",\"fontSize\":16"
            }
        }
        if !el.points.isEmpty {
            let pts = el.points.map { pt -> String in
                let xs = BrulionCanvasHelpers.formatFiniteNumber(pt.x)
                let ys = BrulionCanvasHelpers.formatFiniteNumber(pt.y)
                if excalidrawV2 {
                    return "[\(xs),\(ys)]"
                }
                let ps = BrulionCanvasHelpers.formatFiniteNumber(pt.pressure)
                return "{\"x\":\(xs),\"y\":\(ys),\"pressure\":\(ps)}"
            }.joined(separator: ",")
            json += ",\"points\":[\(pts)]"
        } else if excalidrawV2 && (el.kind == .line || el.kind == .arrow) {
            let ws = BrulionCanvasHelpers.formatFiniteNumber(el.width)
            let hs = BrulionCanvasHelpers.formatFiniteNumber(el.height)
            json += ",\"points\":[[0,0],[\(ws),\(hs)]]"
        }
        json += "}"
        return json
    }
}

// MARK: - 4. Code Mode Unified Git-Diff Viewer & Host-Wired PTY Models

public enum BrulionDiffLineKind: String, Sendable, Equatable {
    case context
    case added
    case removed
    case hunkHeader
    case fileHeader
    case meta
}

public struct BrulionDiffLine: Identifiable, Sendable, Equatable {
    public let id: String
    public let kind: BrulionDiffLineKind
    public let oldLine: Int?
    public let newLine: Int?
    public let prefix: String
    public let text: String

    public init(
        id: String,
        kind: BrulionDiffLineKind,
        oldLine: Int?,
        newLine: Int?,
        prefix: String,
        text: String
    ) {
        self.id = id
        self.kind = kind
        self.oldLine = oldLine
        self.newLine = newLine
        self.prefix = prefix
        self.text = text
    }

    public var formattedLine: String {
        switch kind {
        case .hunkHeader, .fileHeader, .meta:
            return text
        case .context, .added, .removed:
            let oldStr = oldLine.map { String(format: "%4d", $0) } ?? "    "
            let newStr = newLine.map { String(format: "%4d", $0) } ?? "    "
            return "\(oldStr) \(newStr) \(prefix)\(text)"
        }
    }
}

public struct BrulionDiffHunk: Identifiable, Sendable, Equatable {
    public let id: String
    public let header: String
    public let oldStart: Int
    public let oldCount: Int
    public let newStart: Int
    public let newCount: Int
    public let lines: [BrulionDiffLine]

    public init(
        id: String,
        header: String,
        oldStart: Int,
        oldCount: Int,
        newStart: Int,
        newCount: Int,
        lines: [BrulionDiffLine]
    ) {
        self.id = id
        self.header = header
        self.oldStart = oldStart
        self.oldCount = oldCount
        self.newStart = newStart
        self.newCount = newCount
        self.lines = lines
    }
}

public struct BrulionDiffFile: Identifiable, Sendable, Equatable {
    public let oldPath: String
    public let newPath: String
    public let status: String
    public let additions: Int
    public let deletions: Int
    public let hunks: [BrulionDiffHunk]
    public let allLines: [BrulionDiffLine]

    public var id: String { displayPath }

    public var displayPath: String {
        let newTrim = newPath.trimmingCharacters(in: .whitespacesAndNewlines)
        if !newTrim.isEmpty && newTrim != "/dev/null" {
            return newTrim
        }
        return oldPath
    }

    public var statsLabel: String {
        "+\(additions) −\(deletions)"
    }

    public init(
        oldPath: String,
        newPath: String,
        status: String,
        additions: Int,
        deletions: Int,
        hunks: [BrulionDiffHunk],
        allLines: [BrulionDiffLine]
    ) {
        self.oldPath = oldPath
        self.newPath = newPath
        self.status = status
        self.additions = additions
        self.deletions = deletions
        self.hunks = hunks
        self.allLines = allLines
    }
}

public enum BrulionGitDiffParser {
    public static func parse(_ unifiedDiff: String) -> [BrulionDiffFile] {
        let trimmed = unifiedDiff.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return [] }

        var text = unifiedDiff
        if trimmed.hasPrefix("{"), let obj = BrulionJsonCodec.parseObject(trimmed) {
            if let d = obj["diff"] as? String {
                text = d
            } else if let p = obj["patch"] as? String {
                text = p
            }
        }

        let normalized = text
            .replacingOccurrences(of: "\r\n", with: "\n")
            .replacingOccurrences(of: "\r", with: "\n")
        let rawLines = normalized.components(separatedBy: "\n")

        var files: [BrulionDiffFile] = []
        var oldPath = ""
        var newPath = ""
        var status = "modified"
        var additions = 0
        var deletions = 0
        var hunks: [BrulionDiffHunk] = []
        var allLines: [BrulionDiffLine] = []
        var currentHunkLines: [BrulionDiffLine]?
        var currentHunkHeader = ""
        var hOldStart = 0
        var hOldCount = 0
        var hNewStart = 0
        var hNewCount = 0
        var curOld = 0
        var curNew = 0
        var inFile = false
        var lineSeq = 0

        func nextLineId() -> String {
            lineSeq += 1
            return "dl-\(lineSeq)"
        }

        func flushHunk() {
            if let lines = currentHunkLines {
                hunks.append(
                    BrulionDiffHunk(
                        id: "hunk-\(files.count)-\(hunks.count)",
                        header: currentHunkHeader,
                        oldStart: hOldStart,
                        oldCount: hOldCount,
                        newStart: hNewStart,
                        newCount: hNewCount,
                        lines: lines
                    )
                )
                currentHunkLines = nil
            }
        }

        func flushFile() {
            flushHunk()
            if inFile && (!oldPath.isEmpty || !newPath.isEmpty || !allLines.isEmpty) {
                files.append(
                    BrulionDiffFile(
                        oldPath: oldPath,
                        newPath: newPath,
                        status: status,
                        additions: additions,
                        deletions: deletions,
                        hunks: hunks,
                        allLines: allLines
                    )
                )
            }
            oldPath = ""
            newPath = ""
            status = "modified"
            additions = 0
            deletions = 0
            hunks = []
            allLines = []
            inFile = false
        }

        for line in rawLines {
            if line.hasPrefix("diff --git ") {
                flushFile()
                inFile = true
                let parsedPaths = parseDiffGitHeader(line)
                oldPath = parsedPaths.oldPath
                newPath = parsedPaths.newPath
                allLines.append(BrulionDiffLine(id: nextLineId(), kind: .fileHeader, oldLine: nil, newLine: nil, prefix: "", text: line))
                continue
            }

            if line.hasPrefix("new file mode") {
                inFile = true
                status = "added"
                allLines.append(BrulionDiffLine(id: nextLineId(), kind: .meta, oldLine: nil, newLine: nil, prefix: "", text: line))
                continue
            }

            if line.hasPrefix("deleted file mode") {
                inFile = true
                status = "deleted"
                allLines.append(BrulionDiffLine(id: nextLineId(), kind: .meta, oldLine: nil, newLine: nil, prefix: "", text: line))
                continue
            }

            if line.hasPrefix("--- ") {
                if !inFile && currentHunkLines == nil {
                    inFile = true
                }
                let raw = String(line.dropFirst(4)).trimmingCharacters(in: .whitespacesAndNewlines)
                let cleaned = stripPrefix(raw, prefix: "a/")
                if oldPath.isEmpty { oldPath = cleaned }
                if cleaned == "/dev/null" { status = "added" }
                allLines.append(BrulionDiffLine(id: nextLineId(), kind: .meta, oldLine: nil, newLine: nil, prefix: "", text: line))
                continue
            }

            if line.hasPrefix("+++ ") {
                inFile = true
                let raw = String(line.dropFirst(4)).trimmingCharacters(in: .whitespacesAndNewlines)
                let cleaned = stripPrefix(raw, prefix: "b/")
                if newPath.isEmpty { newPath = cleaned }
                if cleaned == "/dev/null" { status = "deleted" }
                allLines.append(BrulionDiffLine(id: nextLineId(), kind: .meta, oldLine: nil, newLine: nil, prefix: "", text: line))
                continue
            }

            if line.hasPrefix("@@ ") {
                flushHunk()
                inFile = true
                currentHunkHeader = line
                let range = parseHunkHeader(line)
                hOldStart = range.oldStart
                hOldCount = range.oldCount
                hNewStart = range.newStart
                hNewCount = range.newCount
                curOld = hOldStart
                curNew = hNewStart
                currentHunkLines = []
                allLines.append(BrulionDiffLine(id: nextLineId(), kind: .hunkHeader, oldLine: nil, newLine: nil, prefix: "", text: line))
                continue
            }

            if currentHunkLines != nil {
                if line.hasPrefix("+") {
                    let dl = BrulionDiffLine(id: nextLineId(), kind: .added, oldLine: nil, newLine: curNew, prefix: "+", text: String(line.dropFirst()))
                    curNew += 1
                    currentHunkLines?.append(dl)
                    allLines.append(dl)
                    additions += 1
                } else if line.hasPrefix("-") {
                    let dl = BrulionDiffLine(id: nextLineId(), kind: .removed, oldLine: curOld, newLine: nil, prefix: "-", text: String(line.dropFirst()))
                    curOld += 1
                    currentHunkLines?.append(dl)
                    allLines.append(dl)
                    deletions += 1
                } else if line.hasPrefix(" ") {
                    let dl = BrulionDiffLine(id: nextLineId(), kind: .context, oldLine: curOld, newLine: curNew, prefix: " ", text: String(line.dropFirst()))
                    curOld += 1
                    curNew += 1
                    currentHunkLines?.append(dl)
                    allLines.append(dl)
                } else if line.hasPrefix("\\") {
                    let dl = BrulionDiffLine(id: nextLineId(), kind: .meta, oldLine: nil, newLine: nil, prefix: "", text: line)
                    currentHunkLines?.append(dl)
                    allLines.append(dl)
                }
                continue
            }

            if inFile && (line.hasPrefix("Binary files ") || line.hasPrefix("index ")) {
                allLines.append(BrulionDiffLine(id: nextLineId(), kind: .meta, oldLine: nil, newLine: nil, prefix: "", text: line))
            }
        }

        flushFile()
        return files
    }

    private static func parseDiffGitHeader(_ line: String) -> (oldPath: String, newPath: String) {
        let rest = String(line.dropFirst("diff --git ".count)).trimmingCharacters(in: .whitespacesAndNewlines)
        if let range = rest.range(of: " b/") {
            let left = String(rest[..<range.lowerBound]).trimmingCharacters(in: .whitespacesAndNewlines)
            let right = String(rest[range.upperBound...]).trimmingCharacters(in: .whitespacesAndNewlines)
            return (stripPrefix(left, prefix: "a/"), right)
        }
        return (rest, rest)
    }

    private static func stripPrefix(_ value: String, prefix: String) -> String {
        value.hasPrefix(prefix) ? String(value.dropFirst(prefix.count)) : value
    }

    private static func parseHunkHeader(_ header: String) -> (oldStart: Int, oldCount: Int, newStart: Int, newCount: Int) {
        guard let first = header.range(of: "@@"),
              let second = header.range(of: "@@", range: first.upperBound..<header.endIndex)
        else {
            return (1, 0, 1, 0)
        }
        let rangePart = String(header[first.upperBound..<second.lowerBound]).trimmingCharacters(in: .whitespacesAndNewlines)
        let parts = rangePart.split(separator: " ").map(String.init)
        let oldR = parts.count >= 1 ? parseRange(parts[0], sign: "-") : (start: 1, count: 0)
        let newR = parts.count >= 2 ? parseRange(parts[1], sign: "+") : (start: 1, count: 0)
        return (oldR.start, oldR.count, newR.start, newR.count)
    }

    private static func parseRange(_ token: String, sign: String) -> (start: Int, count: Int) {
        let stripped = token.hasPrefix(sign) ? String(token.dropFirst(sign.count)) : token
        if let commaIdx = stripped.firstIndex(of: ",") {
            let start = Int(stripped[..<commaIdx]) ?? 1
            let count = Int(stripped[stripped.index(after: commaIdx)...]) ?? 0
            return (start, count)
        }
        return (Int(stripped) ?? 1, 1)
    }
}

public enum BrulionPtySessionState: String, Sendable, Equatable {
    case closed
    case open
    case unavailable
    case error
}

public struct BrulionPtyLine: Identifiable, Sendable, Equatable {
    public let seq: UInt64
    public let stream: String
    public let text: String

    public var id: UInt64 { seq }

    public var formattedLine: String {
        stream.isEmpty || stream == "stdout" ? text : "[\(stream)] \(text)"
    }

    public init(seq: UInt64, stream: String, text: String) {
        self.seq = seq
        self.stream = stream
        self.text = text
    }
}

// MARK: - 5. Localized Honest Fail-Closed Wave 2 Errors (EN / PL / DE)

public enum BrulionWave2Errors {
    public static func formatPtyError(code: String, rawMessage: String, locale: BrulionLocale) -> String {
        switch code {
        case "host_pty_required", "host_process_runtime_required", "delegate_rust_ffi", "host_runtime_required":
            return BrulionA11yString.ptyErrorHostRequired.localized(for: locale)
        case "pty_not_open":
            return BrulionA11yString.ptyErrorNotOpen.localized(for: locale)
        case "app_locked":
            return BrulionA11yString.ptyErrorAppLocked.localized(for: locale)
        default:
            let trimmed = rawMessage.trimmingCharacters(in: .whitespacesAndNewlines)
            if !trimmed.isEmpty {
                return "\(trimmed) (\(code))"
            }
            switch locale {
            case .en: return "PTY session error (\(code))."
            case .pl: return "Błąd sesji PTY (\(code))."
            case .de: return "PTY-Sitzungsfehler (\(code))."
            }
        }
    }

    public static func formatExtensionError(code: String, rawMessage: String, locale: BrulionLocale) -> String {
        switch code {
        case "host_sandbox_vm_required", "delegate_rust_ffi", "host_runtime_required":
            return BrulionA11yString.extErrorSandboxRequired.localized(for: locale)
        case "view_tree_max_depth_exceeded":
            return BrulionA11yString.extErrorMaxDepth.localized(for: locale)
        case "view_tree_max_nodes_exceeded", "view_tree_max_children_exceeded":
            return BrulionA11yString.extErrorMaxNodes.localized(for: locale)
        case "view_tree_unsafe_link":
            return BrulionA11yString.extErrorUnsafeLink.localized(for: locale)
        case "app_locked":
            return BrulionA11yString.extErrorAppLocked.localized(for: locale)
        default:
            let trimmed = rawMessage.trimmingCharacters(in: .whitespacesAndNewlines)
            if !trimmed.isEmpty {
                return "\(trimmed) (\(code))"
            }
            switch locale {
            case .en: return "Extension view error (\(code))."
            case .pl: return "Błąd widoku rozszerzenia (\(code))."
            case .de: return "Fehler der Erweiterungsansicht (\(code))."
            }
        }
    }

    public static func formatCanvasSaveError(rawMessage: String, locale: BrulionLocale) -> String {
        let trimmed = rawMessage.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty {
            return BrulionA11yString.canvasErrorSaveFailed.localized(for: locale)
        }
        switch locale {
        case .en: return "Could not save Canvas board: \(trimmed). Unsaved changes were preserved."
        case .pl: return "Nie udało się zapisać tablicy Canvas: \(trimmed). Niezapisane zmiany zostały zachowane."
        case .de: return "Canvas konnte nicht gespeichert werden: \(trimmed). Ungespeicherte Änderungen bleiben erhalten."
        }
    }

    public static func formatUnsafeLinkError(target: String, locale: BrulionLocale) -> String {
        switch locale {
        case .en: return "Blocked disallowed or invalid link target: \(target)"
        case .pl: return "Zablokowano niebezpieczny lub nieprawidłowy odnośnik: \(target)"
        case .de: return "Unsicherer oder ungültiger Link blockiert: \(target)"
        }
    }
}
