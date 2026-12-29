package io.github.januszbit.brulion.mobile

import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.max
import kotlin.math.roundToInt
import kotlin.math.roundToLong
import kotlin.math.sin

// =============================================================================
// Shared Wave 2 Path Safety & Formatting Helpers
// =============================================================================

internal object BrulionWave2PathSafety {
    /** Validates a vault-relative note/canvas/drawing path, rejecting traversal and unsafe chars. */
    fun normalizeVaultPath(raw: String?): String? {
        if (raw.isNullOrBlank()) return null
        val trimmed = raw.trim()
        if (trimmed.length > 1024) return null
        for (ch in trimmed) {
            if (ch == '\u0000' || ch.code < 0x20 || ch == '\\') return null
        }
        val normalized = trimmed.replace('\\', '/')
        if (normalized.startsWith("/") || normalized.startsWith("~")) return null
        // Reject Windows drive prefixes such as C:/...
        if (normalized.length >= 2 && normalized[1] == ':' && normalized[0].isLetter()) return null
        val segments = normalized.split('/')
        val clean = mutableListOf<String>()
        for (seg in segments) {
            if (seg.isEmpty() || seg == ".") continue
            if (seg == "..") return null
            clean.add(seg)
        }
        if (clean.isEmpty()) return null
        return clean.joinToString("/")
    }

    /** Formats a finite Double safely for JSON without locale-dependent commas. */
    fun formatFiniteDouble(raw: Double): String {
        if (!raw.isFinite()) return "0"
        val scaled = (raw * 1_000_000.0).roundToLong()
        if (scaled == 0L) return "0"
        val sign = if (scaled < 0L) "-" else ""
        val absScaled = abs(scaled)
        val intPart = absScaled / 1_000_000L
        val fracPart = (absScaled % 1_000_000L).toInt()
        if (fracPart == 0) return "$sign$intPart"
        val frac = fracPart.toString().padStart(6, '0').trimEnd('0')
        return "$sign$intPart.$frac"
    }

    /** Sanitizes an identifier for Compose `testTag` values. */
    fun sanitizeId(raw: String): String = buildString(raw.length.coerceAtLeast(1)) {
        for (ch in raw) {
            if (ch.isLetterOrDigit() || ch == '-' || ch == '_' || ch == '.') append(ch) else append('-')
        }
        if (isEmpty()) append("item")
    }

    /** Checks URL safety matching `brulion_canvas` (`http`, `https`, `mailto`, or safe relative path). */
    fun isSafeCanvasUrl(url: String?): Boolean {
        if (url.isNullOrBlank()) return false
        val trimmed = url.trim()
        if (trimmed.length > 8192) return false
        for (ch in url) {
            if (ch.code < 0x20 || ch.code == 0x7F) return false
        }
        var colonIdx = -1
        for (i in trimmed.indices) {
            val ch = trimmed[i]
            if (ch == ':') {
                colonIdx = i
                break
            }
            if (ch == '/' || ch == '?' || ch == '#') break
        }
        if (colonIdx < 0) {
            return normalizeVaultPath(trimmed) != null
        }
        if (colonIdx == 0) return false
        val scheme = trimmed.substring(0, colonIdx).replace(" ", "").lowercase()
        return scheme == "http" || scheme == "https" || scheme == "mailto"
    }

    /** Strict link validation for Extension ViewTree targets (allows only http/https/mailto or vault-safe paths). */
    fun isSafeExtensionLink(target: String?): Boolean {
        if (target.isNullOrBlank()) return false
        val trimmed = target.trim()
        for (ch in trimmed) {
            if (ch.code < 0x20 || ch.code == 0x7F) return false
        }
        if (trimmed.contains(':')) {
            val lower = trimmed.lowercase()
            return isSafeCanvasUrl(trimmed) && (
                lower.startsWith("https://") ||
                    lower.startsWith("http://") ||
                    lower.startsWith("mailto:")
                )
        }
        return normalizeVaultPath(trimmed) != null
    }
}

// =============================================================================
// Interactive Viewport, Canvas 1.0 & Knowledge Graph Layout
// =============================================================================

data class BrulionViewportState(
    val panX: Double = 0.0,
    val panY: Double = 0.0,
    val zoom: Double = DEFAULT_ZOOM,
) {
    val zoomPercent: Int
        get() = (zoom * 100.0).roundToInt()

    val zoomLabel: String
        get() = "$zoomPercent%"

    val panLabel: String
        get() = "(${panX.roundToInt()}, ${panY.roundToInt()})"

    fun panBy(dx: Double, dy: Double): BrulionViewportState {
        val nextX = if (dx.isFinite()) (panX + dx).coerceIn(-MAX_PAN, MAX_PAN) else panX
        val nextY = if (dy.isFinite()) (panY + dy).coerceIn(-MAX_PAN, MAX_PAN) else panY
        return copy(panX = nextX, panY = nextY)
    }

    fun withZoom(nextZoom: Double): BrulionViewportState {
        if (!nextZoom.isFinite()) return this
        return copy(zoom = nextZoom.coerceIn(MIN_ZOOM, MAX_ZOOM))
    }

    fun zoomBy(delta: Double): BrulionViewportState {
        if (!delta.isFinite()) return this
        return withZoom(zoom + delta)
    }

    fun reset(): BrulionViewportState = BrulionViewportState()

    fun worldToScreen(worldX: Double, worldY: Double): Pair<Double, Double> =
        (worldX * zoom + panX) to (worldY * zoom + panY)

    fun screenToWorld(screenX: Double, screenY: Double): Pair<Double, Double> =
        ((screenX - panX) / zoom) to ((screenY - panY) / zoom)

    companion object {
        const val MIN_ZOOM = 0.25
        const val MAX_ZOOM = 4.0
        const val DEFAULT_ZOOM = 1.0
        const val ZOOM_STEP = 0.25
        const val MAX_PAN = 100_000.0
    }
}

enum class CanvasNodeKind(val wire: String) {
    Text("text"),
    File("file"),
    Link("link"),
    Group("group"),
    ;

    companion object {
        fun fromWire(raw: String?): CanvasNodeKind = when (raw?.trim()?.lowercase()) {
            "file" -> File
            "link" -> Link
            "group" -> Group
            else -> Text
        }
    }
}

data class CanvasNodeItem(
    val id: String,
    val kind: CanvasNodeKind = CanvasNodeKind.Text,
    val x: Double = 0.0,
    val y: Double = 0.0,
    val width: Double = DEFAULT_WIDTH,
    val height: Double = DEFAULT_HEIGHT,
    val label: String = "",
    val file: String = "",
) {
    val displayLabel: String
        get() = when {
            label.isNotBlank() -> label
            file.isNotBlank() -> BrulionFormatters.fileDisplayName(file)
            else -> id
        }

    companion object {
        const val DEFAULT_WIDTH = 200.0
        const val DEFAULT_HEIGHT = 96.0
    }
}

data class CanvasEdgeItem(
    val id: String,
    val fromNode: String,
    val toNode: String,
    val label: String = "",
)

data class CanvasDocModel(
    val path: String,
    val nodes: List<CanvasNodeItem> = emptyList(),
    val edges: List<CanvasEdgeItem> = emptyList(),
)

object BrulionCanvasCodec {
    fun decodeDoc(path: String, rawJson: String): CanvasDocModel {
        val root = BrulionJson.unwrap(rawJson) as? BrulionJsonValue.Obj
            ?: return CanvasDocModel(path = path)
        val nodesArr = root.arr("nodes")
        val nodes = nodesArr.mapIndexedNotNull { idx, item ->
            val obj = item as? BrulionJsonValue.Obj ?: return@mapIndexedNotNull null
            val id = obj.str("id").orEmpty().ifBlank { "node-${idx + 1}" }
            val kind = CanvasNodeKind.fromWire(obj.str("type", "kind"))
            val x = obj.double("x")?.takeIf { it.isFinite() } ?: 0.0
            val y = obj.double("y")?.takeIf { it.isFinite() } ?: 0.0
            val w = obj.double("width")?.takeIf { it.isFinite() && it > 0.0 } ?: CanvasNodeItem.DEFAULT_WIDTH
            val h = obj.double("height")?.takeIf { it.isFinite() && it > 0.0 } ?: CanvasNodeItem.DEFAULT_HEIGHT
            val file = obj.str("file").orEmpty()
            val label = when (kind) {
                CanvasNodeKind.File -> obj.str("label", "text").orEmpty().ifBlank { BrulionFormatters.fileDisplayName(file) }
                CanvasNodeKind.Link -> obj.str("url", "label", "text").orEmpty()
                CanvasNodeKind.Group -> obj.str("label", "text").orEmpty()
                CanvasNodeKind.Text -> obj.str("text", "label").orEmpty()
            }
            CanvasNodeItem(id = id, kind = kind, x = x, y = y, width = w, height = h, label = label, file = file)
        }
        val edgesArr = root.arr("edges")
        val edges = edgesArr.mapIndexedNotNull { idx, item ->
            val obj = item as? BrulionJsonValue.Obj ?: return@mapIndexedNotNull null
            val from = obj.str("fromNode", "from_node", "from").orEmpty()
            val to = obj.str("toNode", "to_node", "to").orEmpty()
            if (from.isBlank() || to.isBlank()) return@mapIndexedNotNull null
            val id = obj.str("id").orEmpty().ifBlank { "edge-${idx + 1}" }
            val label = obj.str("label").orEmpty()
            CanvasEdgeItem(id = id, fromNode = from, toNode = to, label = label)
        }
        return CanvasDocModel(path = path, nodes = nodes, edges = edges)
    }

    /** Serializes a Canvas 1.0 document, returning `Pair(json, errorMessage)`. */
    fun serializeJson(doc: CanvasDocModel): Pair<String?, String> {
        val seenIds = HashSet<String>(doc.nodes.size)
        val out = StringBuilder(256 + doc.nodes.size * 128 + doc.edges.size * 96)
        out.append("{\"nodes\":[")
        for ((idx, n) in doc.nodes.withIndex()) {
            if (n.id.isBlank()) {
                return null to "Canvas node id must be non-empty."
            }
            if (!seenIds.add(n.id)) {
                return null to "Duplicate canvas node id '${n.id}'."
            }
            if (!n.x.isFinite() || !n.y.isFinite() || !n.width.isFinite() || !n.height.isFinite()) {
                return null to "Canvas node '${n.id}' has non-finite geometry."
            }
            val w = if (n.width > 0.0) n.width else CanvasNodeItem.DEFAULT_WIDTH
            val h = if (n.height > 0.0) n.height else CanvasNodeItem.DEFAULT_HEIGHT
            if (idx > 0) out.append(',')
            out.append("{\"id\":\"").append(BrulionJson.escape(n.id))
            out.append("\",\"type\":\"").append(n.kind.wire)
            out.append("\",\"x\":").append(BrulionWave2PathSafety.formatFiniteDouble(n.x))
            out.append(",\"y\":").append(BrulionWave2PathSafety.formatFiniteDouble(n.y))
            out.append(",\"width\":").append(BrulionWave2PathSafety.formatFiniteDouble(w))
            out.append(",\"height\":").append(BrulionWave2PathSafety.formatFiniteDouble(h))
            when (n.kind) {
                CanvasNodeKind.File -> {
                    val rawPath = n.file.ifBlank { n.label }
                    val safe = BrulionWave2PathSafety.normalizeVaultPath(rawPath)
                        ?: return null to "Canvas file node '${n.id}' has invalid path."
                    out.append(",\"file\":\"").append(BrulionJson.escape(safe)).append('"')
                }
                CanvasNodeKind.Link -> {
                    if (!BrulionWave2PathSafety.isSafeCanvasUrl(n.label)) {
                        return null to "Canvas link node '${n.id}' has disallowed URL."
                    }
                    out.append(",\"url\":\"").append(BrulionJson.escape(n.label.trim())).append('"')
                }
                CanvasNodeKind.Group -> {
                    if (n.label.isNotBlank()) {
                        out.append(",\"label\":\"").append(BrulionJson.escape(n.label)).append('"')
                    }
                }
                CanvasNodeKind.Text -> {
                    out.append(",\"text\":\"").append(BrulionJson.escape(n.label)).append('"')
                }
            }
            out.append('}')
        }
        out.append("],\"edges\":[")
        var emittedEdges = 0
        for (e in doc.edges) {
            if (e.fromNode !in seenIds || e.toNode !in seenIds) continue
            if (emittedEdges > 0) out.append(',')
            emittedEdges++
            val edgeId = e.id.ifBlank { "edge-$emittedEdges" }
            out.append("{\"id\":\"").append(BrulionJson.escape(edgeId))
            out.append("\",\"fromNode\":\"").append(BrulionJson.escape(e.fromNode))
            out.append("\",\"toNode\":\"").append(BrulionJson.escape(e.toNode)).append('"')
            if (e.label.isNotBlank()) {
                out.append(",\"label\":\"").append(BrulionJson.escape(e.label)).append('"')
            }
            out.append('}')
        }
        out.append("]}")
        return out.toString() to ""
    }

    /** Reverse z-order hit-test in viewport screen space. */
    fun hitTestNode(
        doc: CanvasDocModel?,
        viewport: BrulionViewportState,
        screenX: Double,
        screenY: Double,
    ): CanvasNodeItem? {
        if (doc == null || doc.nodes.isEmpty() || !screenX.isFinite() || !screenY.isFinite()) return null
        val (wx, wy) = viewport.screenToWorld(screenX, screenY)
        for (i in doc.nodes.indices.reversed()) {
            val n = doc.nodes[i]
            val w = if (n.width > 0.0) n.width else CanvasNodeItem.DEFAULT_WIDTH
            val h = if (n.height > 0.0) n.height else CanvasNodeItem.DEFAULT_HEIGHT
            if (wx >= n.x && wx <= n.x + w && wy >= n.y && wy <= n.y + h) {
                return n
            }
        }
        return null
    }
}

data class GraphNodeItem(
    val id: String,
    val title: String,
    val degree: Int = 0,
)

data class GraphEdgeItem(
    val source: String,
    val target: String,
)

data class GraphDataModel(
    val nodes: List<GraphNodeItem> = emptyList(),
    val edges: List<GraphEdgeItem> = emptyList(),
)

data class GraphLayoutNode(
    val id: String,
    val title: String,
    val degree: Int,
    val x: Double,
    val y: Double,
) {
    val displayTitle: String
        get() = title.ifBlank { id }
}

object BrulionGraphLayout {
    fun decodeGraphData(rawJson: String): GraphDataModel {
        val root = BrulionJson.unwrap(rawJson) as? BrulionJsonValue.Obj ?: return GraphDataModel()
        val nodes = root.arr("nodes").mapNotNull { item ->
            val obj = item as? BrulionJsonValue.Obj ?: return@mapNotNull null
            val id = obj.str("id", "path").orEmpty()
            if (id.isBlank()) return@mapNotNull null
            val title = obj.str("title", "label", "name").orEmpty().ifBlank { BrulionFormatters.fileDisplayName(id) }
            val deg = obj.long("degree", "links", "linkCount")?.toInt() ?: 0
            GraphNodeItem(id = id, title = title, degree = deg.coerceAtLeast(0))
        }
        val edges = root.arr("edges", "links").mapNotNull { item ->
            val obj = item as? BrulionJsonValue.Obj ?: return@mapNotNull null
            val src = obj.str("source", "from", "fromNode").orEmpty()
            val dst = obj.str("target", "to", "toNode").orEmpty()
            if (src.isBlank() || dst.isBlank()) return@mapNotNull null
            GraphEdgeItem(source = src, target = dst)
        }
        return GraphDataModel(nodes = nodes, edges = edges)
    }

    fun fromPagesFallback(pages: List<PageMeta>): GraphDataModel =
        GraphDataModel(
            nodes = pages.map { GraphNodeItem(id = it.path, title = it.title, degree = it.linkCount) },
            edges = emptyList(),
        )

    fun computeRadialLayout(
        graph: GraphDataModel?,
        centerX: Double = 260.0,
        centerY: Double = 160.0,
        radius: Double = 110.0,
    ): List<GraphLayoutNode> {
        if (graph == null || graph.nodes.isEmpty()) return emptyList()
        if (graph.nodes.size == 1) {
            val only = graph.nodes[0]
            return listOf(GraphLayoutNode(only.id, only.title, only.degree, centerX, centerY))
        }
        val count = graph.nodes.size
        val step = (2.0 * PI) / count.toDouble()
        val scaledRadius = max(radius, count * 20.0)
        return graph.nodes.mapIndexed { idx, node ->
            val angle = -PI / 2.0 + idx * step
            GraphLayoutNode(
                id = node.id,
                title = node.title,
                degree = node.degree,
                x = centerX + cos(angle) * scaledRadius,
                y = centerY + sin(angle) * scaledRadius,
            )
        }
    }

    fun hitTestNode(
        nodes: List<GraphLayoutNode>,
        viewport: BrulionViewportState,
        screenX: Double,
        screenY: Double,
        hitRadiusScreen: Double = 32.0,
    ): GraphLayoutNode? {
        if (nodes.isEmpty() || !screenX.isFinite() || !screenY.isFinite()) return null
        val r2 = hitRadiusScreen * hitRadiusScreen
        var best: GraphLayoutNode? = null
        var bestDist2 = r2
        for (node in nodes) {
            val (sx, sy) = viewport.worldToScreen(node.x, node.y)
            val dx = screenX - sx
            val dy = screenY - sy
            val d2 = dx * dx + dy * dy
            if (d2 <= bestDist2) {
                bestDist2 = d2
                best = node
            }
        }
        return best
    }
}

// =============================================================================
// Declarative Extension ViewTree Model & Safe Bounded Decoder
// =============================================================================

enum class ExtensionViewTreeNodeKind(val wire: String) {
    Column("column"),
    Row("row"),
    Card("card"),
    Grid("grid"),
    Heading("heading"),
    Text("text"),
    Button("button"),
    Input("input"),
    Toggle("toggle"),
    ListNode("list"),
    Badge("badge"),
    Divider("divider"),
    Link("link"),
    Open("open"),
    Check("check"),
    Stats("stats"),
    Empty("empty"),
    Progress("progress"),
    Markdown("markdown"),
    Unknown("unknown"),
    ;

    companion object {
        fun fromWire(raw: String?): ExtensionViewTreeNodeKind = when (raw?.trim()?.lowercase()) {
            "column", "col" -> Column
            "row" -> Row
            "card" -> Card
            "grid" -> Grid
            "heading" -> Heading
            "text" -> Text
            "button" -> Button
            "input" -> Input
            "toggle" -> Toggle
            "list" -> ListNode
            "badge" -> Badge
            "divider" -> Divider
            "link" -> Link
            "open" -> Open
            "check" -> Check
            "stats" -> Stats
            "empty" -> Empty
            "progress" -> Progress
            "markdown" -> Markdown
            else -> Unknown
        }
    }
}

data class ExtensionViewTreeNode(
    val id: String,
    val kind: ExtensionViewTreeNodeKind,
    val text: String = "",
    val title: String = "",
    val value: String = "",
    val placeholder: String = "",
    val tone: String = "",
    val checked: Boolean = false,
    val numericValue: Double = 0.0,
    val numericMax: Double = 1.0,
    val actionId: String = "",
    val target: String = "",
    val extId: String = "",
    val depth: Int = 0,
    val children: List<ExtensionViewTreeNode> = emptyList(),
) {
    val isButton: Boolean get() = kind == ExtensionViewTreeNodeKind.Button || kind == ExtensionViewTreeNodeKind.Open
    val isLink: Boolean get() = kind == ExtensionViewTreeNodeKind.Link
    val isToggle: Boolean get() = kind == ExtensionViewTreeNodeKind.Toggle || kind == ExtensionViewTreeNodeKind.Check
    val isInput: Boolean get() = kind == ExtensionViewTreeNodeKind.Input
    val isHeading: Boolean get() = kind == ExtensionViewTreeNodeKind.Heading
    val displayLabel: String
        get() = when (kind) {
            ExtensionViewTreeNodeKind.Divider -> "────────────────"
            ExtensionViewTreeNodeKind.Badge -> if (value.isBlank()) text else "$text: $value"
            ExtensionViewTreeNodeKind.Progress -> {
                val base = title.ifBlank { text }
                val num = BrulionWave2PathSafety.formatFiniteDouble(numericValue)
                val mx = BrulionWave2PathSafety.formatFiniteDouble(numericMax)
                "$base ($num/$mx)"
            }
            ExtensionViewTreeNodeKind.Heading -> text.ifBlank { title }
            ExtensionViewTreeNodeKind.Empty -> if (title.isBlank()) text else "$title — $text"
            ExtensionViewTreeNodeKind.Card -> title.ifBlank { text }
            ExtensionViewTreeNodeKind.Button, ExtensionViewTreeNodeKind.Open, ExtensionViewTreeNodeKind.Link ->
                text.ifBlank { title.ifBlank { target } }
            ExtensionViewTreeNodeKind.Toggle, ExtensionViewTreeNodeKind.Check -> text.ifBlank { title }
            ExtensionViewTreeNodeKind.Input -> title.ifBlank { text.ifBlank { placeholder } }
            else -> text.ifBlank { title.ifBlank { value } }
        }
}

data class ExtensionViewTreeDecodeResult(
    val ok: Boolean,
    val extId: String = "",
    val viewId: String = "",
    val title: String = "",
    val root: ExtensionViewTreeNode? = null,
    val flatNodes: List<ExtensionViewTreeNode> = emptyList(),
    val errorCode: String = "",
    val errorMessage: String = "",
)

object BrulionViewTreeDecoder {
    const val MAX_DEPTH = 16
    const val MAX_NODES = 512
    const val MAX_CHILDREN_PER_NODE = 128

    private class ViewTreeLimitException(val code: String, override val message: String) : RuntimeException(message)

    fun decode(rawJson: String?, defaultExtId: String = "", defaultViewId: String = ""): ExtensionViewTreeDecodeResult {
        if (rawJson.isNullOrBlank()) {
            return fail("view_tree_empty", "Extension view payload is empty.", defaultExtId, defaultViewId)
        }
        val unwrapped = BrulionJson.unwrap(rawJson)
        if (unwrapped == null) {
            if (estimateMaxNestingDepth(rawJson) > MAX_DEPTH) {
                return fail(
                    "view_tree_max_depth_exceeded",
                    "Extension ViewTree exceeds maximum nesting depth ($MAX_DEPTH).",
                    defaultExtId,
                    defaultViewId,
                )
            }
            return fail("view_tree_malformed_json", "Malformed extension ViewTree JSON.", defaultExtId, defaultViewId)
        }
        val rootObj = unwrapped as? BrulionJsonValue.Obj
            ?: return fail("view_tree_invalid_root", "Extension view payload must be a JSON object.", defaultExtId, defaultViewId)

        return try {
            // Detect Blood ExtensionViewResult shape: { ext_id, view_id, title, stats, rows }
            if (!rootObj.fields.containsKey("type") &&
                !rootObj.fields.containsKey("kind") &&
                (rootObj.fields.containsKey("stats") || rootObj.fields.containsKey("rows"))
            ) {
                decodeBloodExtensionViewResult(rootObj, defaultExtId, defaultViewId)
            } else {
                val extId = rootObj.str("ext_id", "extId").orEmpty().ifBlank { defaultExtId }
                val viewId = rootObj.str("view_id", "viewId").orEmpty().ifBlank { defaultViewId }
                val docTitle = rootObj.str("title").orEmpty()
                val treeObj = when {
                    rootObj.fields.containsKey("type") || rootObj.fields.containsKey("kind") -> rootObj
                    rootObj.obj("tree") != null -> rootObj.obj("tree")!!
                    rootObj.obj("view") != null -> rootObj.obj("view")!!
                    else -> rootObj
                }
                val counter = intArrayOf(0)
                val flat = mutableListOf<ExtensionViewTreeNode>()
                val parsed = parseNode(treeObj, extId, depth = 0, counter = counter, flat = flat)
                val title = docTitle.ifBlank { if (parsed.isHeading) parsed.displayLabel else viewId }
                ExtensionViewTreeDecodeResult(
                    ok = true,
                    extId = extId,
                    viewId = viewId,
                    title = title,
                    root = parsed,
                    flatNodes = flat,
                )
            }
        } catch (ex: ViewTreeLimitException) {
            fail(ex.code, ex.message, defaultExtId, defaultViewId)
        }
    }

    private fun decodeBloodExtensionViewResult(
        root: BrulionJsonValue.Obj,
        defaultExtId: String,
        defaultViewId: String,
    ): ExtensionViewTreeDecodeResult {
        val extId = root.str("ext_id", "extId").orEmpty().ifBlank { defaultExtId }
        val viewId = root.str("view_id", "viewId").orEmpty().ifBlank { defaultViewId }
        val title = root.str("title").orEmpty().ifBlank { viewId }

        var counter = 0
        val flat = mutableListOf<ExtensionViewTreeNode>()
        val children = mutableListOf<ExtensionViewTreeNode>()

        val heading = ExtensionViewTreeNode(
            id = "vt-${++counter}",
            kind = ExtensionViewTreeNodeKind.Heading,
            text = title,
            title = title,
            extId = extId,
            depth = 1,
        )
        children.add(heading)
        flat.add(heading)

        val statsItems = root.arr("stats")
        if (statsItems.isNotEmpty()) {
            val statChildren = mutableListOf<ExtensionViewTreeNode>()
            for (s in statsItems) {
                if (counter >= MAX_NODES) break
                val sObj = s as? BrulionJsonValue.Obj ?: continue
                val badge = ExtensionViewTreeNode(
                    id = "vt-${++counter}",
                    kind = ExtensionViewTreeNodeKind.Badge,
                    text = sObj.str("label").orEmpty(),
                    title = sObj.str("label").orEmpty(),
                    value = sObj.str("value").orEmpty(),
                    tone = "accent",
                    extId = extId,
                    depth = 2,
                )
                statChildren.add(badge)
                flat.add(badge)
            }
            if (statChildren.isNotEmpty()) {
                children.add(
                    ExtensionViewTreeNode(
                        id = "vt-${++counter}",
                        kind = ExtensionViewTreeNodeKind.Row,
                        title = "Stats",
                        extId = extId,
                        depth = 1,
                        children = statChildren,
                    ),
                )
            }
        }

        val rowsItems = root.arr("rows")
        if (rowsItems.isNotEmpty()) {
            val rowChildren = mutableListOf<ExtensionViewTreeNode>()
            for (r in rowsItems) {
                if (counter >= MAX_NODES) break
                val txt = when (r) {
                    is BrulionJsonValue.Str -> r.value
                    is BrulionJsonValue.Obj -> r.str("text", "label", "title", "value").orEmpty()
                    else -> ""
                }
                if (txt.isBlank()) continue
                val item = ExtensionViewTreeNode(
                    id = "vt-${++counter}",
                    kind = ExtensionViewTreeNodeKind.Text,
                    text = txt,
                    extId = extId,
                    depth = 2,
                )
                rowChildren.add(item)
                flat.add(item)
            }
            if (rowChildren.isNotEmpty()) {
                children.add(
                    ExtensionViewTreeNode(
                        id = "vt-${++counter}",
                        kind = ExtensionViewTreeNodeKind.ListNode,
                        title = "Items",
                        extId = extId,
                        depth = 1,
                        children = rowChildren,
                    ),
                )
            }
        }

        if (children.size == 1) {
            val empty = ExtensionViewTreeNode(
                id = "vt-${++counter}",
                kind = ExtensionViewTreeNodeKind.Empty,
                text = "No items reported by this extension view.",
                title = title,
                extId = extId,
                depth = 1,
            )
            children.add(empty)
            flat.add(empty)
        }

        val rootNode = ExtensionViewTreeNode(
            id = "vt-root",
            kind = ExtensionViewTreeNodeKind.Column,
            title = title,
            extId = extId,
            depth = 0,
            children = children,
        )
        return ExtensionViewTreeDecodeResult(
            ok = true,
            extId = extId,
            viewId = viewId,
            title = title,
            root = rootNode,
            flatNodes = flat,
        )
    }

    private fun parseNode(
        el: BrulionJsonValue.Obj,
        extId: String,
        depth: Int,
        counter: IntArray,
        flat: MutableList<ExtensionViewTreeNode>,
    ): ExtensionViewTreeNode {
        if (depth > MAX_DEPTH) {
            throw ViewTreeLimitException(
                "view_tree_max_depth_exceeded",
                "Extension ViewTree exceeds maximum nesting depth ($MAX_DEPTH).",
            )
        }
        if (counter[0] >= MAX_NODES) {
            throw ViewTreeLimitException(
                "view_tree_max_nodes_exceeded",
                "Extension ViewTree exceeds maximum node count ($MAX_NODES).",
            )
        }
        counter[0]++
        val kind = ExtensionViewTreeNodeKind.fromWire(el.str("type", "kind"))
        val id = el.str("id").orEmpty().ifBlank { "vt-${counter[0]}" }
        val text = el.str("text", "label", "content").orEmpty()
        val title = el.str("title").orEmpty()
        val value = el.str("value").orEmpty()
        val placeholder = el.str("placeholder").orEmpty()
        val tone = el.str("tone").orEmpty()
        val checked = el.bool("checked", "value", "enabled") ?: false
        val numVal = el.double("value")?.takeIf { it.isFinite() } ?: 0.0
        val rawMax = el.double("max")?.takeIf { it.isFinite() && it > 0.0 } ?: 1.0
        val actionId = el.str("action", "command", "onClick", "actionId").orEmpty()
        val target = el.str("target", "href", "page", "view", "url").orEmpty()

        // Enforce safe target validation at decode time so unsafe links never reach the UI.
        if (kind == ExtensionViewTreeNodeKind.Link && target.isNotBlank() && !BrulionWave2PathSafety.isSafeExtensionLink(target)) {
            throw ViewTreeLimitException(
                "view_tree_unsafe_link",
                "Extension ViewTree link target '$target' is blocked by security policy.",
            )
        }
        if (kind == ExtensionViewTreeNodeKind.Open && target.isNotBlank() && BrulionWave2PathSafety.normalizeVaultPath(target) == null) {
            throw ViewTreeLimitException(
                "view_tree_unsafe_link",
                "Extension ViewTree open target '$target' is blocked by security policy.",
            )
        }

        val emitSelf = (
            kind != ExtensionViewTreeNodeKind.Column &&
                kind != ExtensionViewTreeNodeKind.Row &&
                kind != ExtensionViewTreeNodeKind.Grid &&
                kind != ExtensionViewTreeNodeKind.ListNode
            ) || title.isNotBlank() || text.isNotBlank()

        val selfSlot = if (emitSelf) {
            val idx = flat.size
            flat.add(ExtensionViewTreeNode(id = id, kind = kind, extId = extId, depth = depth))
            idx
        } else {
            -1
        }

        val children = mutableListOf<ExtensionViewTreeNode>()
        val rawKids = el.fields["children"] as? BrulionJsonValue.Arr
        val rawItems = el.fields["items"] as? BrulionJsonValue.Arr
        when {
            rawKids != null -> {
                if (rawKids.items.size > MAX_CHILDREN_PER_NODE) {
                    throw ViewTreeLimitException(
                        "view_tree_max_children_exceeded",
                        "Extension ViewTree node '$id' exceeds maximum child count ($MAX_CHILDREN_PER_NODE).",
                    )
                }
                for (childVal in rawKids.items) {
                    val childObj = childVal as? BrulionJsonValue.Obj
                        ?: throw ViewTreeLimitException("view_tree_malformed_json", "ViewTree child must be a JSON object.")
                    children.add(parseNode(childObj, extId, depth + 1, counter, flat))
                }
            }
            rawItems != null -> {
                if (rawItems.items.size > MAX_CHILDREN_PER_NODE) {
                    throw ViewTreeLimitException(
                        "view_tree_max_children_exceeded",
                        "Extension ViewTree node '$id' exceeds maximum item count ($MAX_CHILDREN_PER_NODE).",
                    )
                }
                for (itemVal in rawItems.items) {
                    when (itemVal) {
                        is BrulionJsonValue.Obj -> children.add(parseNode(itemVal, extId, depth + 1, counter, flat))
                        is BrulionJsonValue.Str -> {
                            if (counter[0] >= MAX_NODES) {
                                throw ViewTreeLimitException(
                                    "view_tree_max_nodes_exceeded",
                                    "Extension ViewTree exceeds maximum node count ($MAX_NODES).",
                                )
                            }
                            counter[0]++
                            val txtNode = ExtensionViewTreeNode(
                                id = "vt-${counter[0]}",
                                kind = ExtensionViewTreeNodeKind.Text,
                                text = itemVal.value,
                                extId = extId,
                                depth = depth + 1,
                            )
                            children.add(txtNode)
                            flat.add(txtNode)
                        }
                        else -> Unit
                    }
                }
            }
        }

        val node = ExtensionViewTreeNode(
            id = id,
            kind = kind,
            text = text,
            title = title,
            value = value,
            placeholder = placeholder,
            tone = tone,
            checked = checked,
            numericValue = numVal,
            numericMax = rawMax,
            actionId = actionId,
            target = target,
            extId = extId,
            depth = depth,
            children = children,
        )
        if (selfSlot >= 0) {
            flat[selfSlot] = node
        }
        return node
    }

    private fun estimateMaxNestingDepth(raw: String): Int {
        var cur = 0
        var maxD = 0
        var inStr = false
        var escaped = false
        for (ch in raw) {
            if (inStr) {
                if (escaped) {
                    escaped = false
                } else if (ch == '\\') {
                    escaped = true
                } else if (ch == '"') {
                    inStr = false
                }
                continue
            }
            when (ch) {
                '"' -> inStr = true
                '{' -> {
                    cur++
                    if (cur > maxD) maxD = cur
                }
                '}' -> if (cur > 0) cur--
            }
        }
        return maxD
    }

    private fun fail(code: String, message: String, extId: String, viewId: String): ExtensionViewTreeDecodeResult =
        ExtensionViewTreeDecodeResult(
            ok = false,
            extId = extId,
            viewId = viewId,
            errorCode = code,
            errorMessage = message,
        )
}

// =============================================================================
// Excalidraw-Compatible Vector DrawingBoard Model & Undo/Redo Document
// =============================================================================

enum class VectorDrawingTool(val id: String) {
    Select("select"),
    Pen("pen"),
    Rect("rect"),
    Ellipse("ellipse"),
    Arrow("arrow"),
    Text("text"),
}

enum class DrawingElementKind(val wire: String) {
    Freedraw("freedraw"),
    Rectangle("rectangle"),
    Ellipse("ellipse"),
    Diamond("diamond"),
    Line("line"),
    Arrow("arrow"),
    Text("text"),
    ;

    companion object {
        fun fromWire(raw: String?): DrawingElementKind? = when (raw?.trim()?.lowercase()) {
            "freedraw" -> Freedraw
            "rectangle" -> Rectangle
            "ellipse" -> Ellipse
            "diamond" -> Diamond
            "line" -> Line
            "arrow" -> Arrow
            "text" -> Text
            else -> null
        }
    }
}

data class DrawingVectorPoint(
    val x: Double,
    val y: Double,
    val pressure: Double = 0.5,
)

data class DrawingVectorElement(
    val id: String,
    val kind: DrawingElementKind,
    val x: Double,
    val y: Double,
    val width: Double,
    val height: Double,
    val points: List<DrawingVectorPoint> = emptyList(),
    val strokeColor: String = "#ededf0",
    val backgroundColor: String = "transparent",
    val strokeWidth: Double = 2.0,
    val opacity: Int = 100,
    val text: String = "",
    val angle: Double = 0.0,
) {
    fun hitTest(px: Double, py: Double, tolerance: Double = 10.0): Boolean {
        if (!px.isFinite() || !py.isFinite()) return false
        var minX = x - tolerance
        var minY = y - tolerance
        var maxX = x + max(width, 24.0) + tolerance
        var maxY = y + max(height, 20.0) + tolerance
        if ((kind == DrawingElementKind.Freedraw || kind == DrawingElementKind.Line || kind == DrawingElementKind.Arrow) && points.isNotEmpty()) {
            var lMinX = Double.POSITIVE_INFINITY
            var lMinY = Double.POSITIVE_INFINITY
            var lMaxX = Double.NEGATIVE_INFINITY
            var lMaxY = Double.NEGATIVE_INFINITY
            for (pt in points) {
                val wx = x + pt.x
                val wy = y + pt.y
                if (wx < lMinX) lMinX = wx
                if (wy < lMinY) lMinY = wy
                if (wx > lMaxX) lMaxX = wx
                if (wy > lMaxY) lMaxY = wy
            }
            minX = lMinX - tolerance
            minY = lMinY - tolerance
            maxX = lMaxX + tolerance
            maxY = lMaxY + tolerance
        }
        return px in minX..maxX && py in minY..maxY
    }
}

object BrulionDrawingPalette {
    val Nocny2Swatches: List<String> = listOf(
        "#ededf0",
        "#ff7a66",
        "#86b7ff",
        "#7fd1a8",
        "#f2b33d",
        "#a9a9b1",
    )

    val Papier2Swatches: List<String> = listOf(
        "#1f2430",
        "#b8461c",
        "#2a5fc0",
        "#15633c",
        "#744800",
        "#4c5361",
    )

    val FillSwatches: List<String> = listOf(
        "transparent",
        "#141417",
        "#2a1715",
        "#122433",
        "#142b1d",
        "#f0f2f5",
    )

    fun parseHexColorArgb(hex: String, fallback: Long = 0xFFEDEDF0L): Long {
        val clean = hex.trim()
        if (clean.equals("transparent", ignoreCase = true)) return 0x00000000L
        if (!clean.startsWith('#')) return fallback
        val digits = clean.substring(1)
        return when (digits.length) {
            3 -> {
                val r = digits[0].toString().repeat(2).toLongOrNull(16) ?: return fallback
                val g = digits[1].toString().repeat(2).toLongOrNull(16) ?: return fallback
                val b = digits[2].toString().repeat(2).toLongOrNull(16) ?: return fallback
                (0xFFL shl 24) or (r shl 16) or (g shl 8) or b
            }
            6 -> {
                val rgb = digits.toLongOrNull(16) ?: return fallback
                (0xFFL shl 24) or rgb
            }
            8 -> {
                val r = digits.substring(0, 2).toLongOrNull(16) ?: return fallback
                val g = digits.substring(2, 4).toLongOrNull(16) ?: return fallback
                val b = digits.substring(4, 6).toLongOrNull(16) ?: return fallback
                val a = digits.substring(6, 8).toLongOrNull(16) ?: return fallback
                (a shl 24) or (r shl 16) or (g shl 8) or b
            }
            else -> fallback
        }
    }
}

/**
 * Immutable snapshot container for the Excalidraw-compatible vector drawing board with
 * bounded undo/redo history (`MAX_UNDO_HISTORY = 100`) and lossless `.drawing.json` v1 /
 * Excalidraw v2 serialization.
 */
data class BrulionDrawingDocumentState(
    val elements: List<DrawingVectorElement> = emptyList(),
    val undoStack: List<List<DrawingVectorElement>> = emptyList(),
    val redoStack: List<List<DrawingVectorElement>> = emptyList(),
    val activeTool: VectorDrawingTool = VectorDrawingTool.Pen,
    val strokeColor: String = "#ff7a66",
    val fillColor: String = "transparent",
    val strokeWidth: Double = 2.0,
    val backgroundHex: String = "#141417",
    val selectedElementId: String? = null,
    val isDirty: Boolean = false,
    val nextId: Int = 1,
) {
    val canUndo: Boolean get() = undoStack.isNotEmpty()
    val canRedo: Boolean get() = redoStack.isNotEmpty()
    val selectedElement: DrawingVectorElement?
        get() = selectedElementId?.let { id -> elements.firstOrNull { it.id == id } }

    fun pushUndo(): BrulionDrawingDocumentState {
        val trimmed = if (undoStack.size >= MAX_UNDO_HISTORY) {
            undoStack.drop(undoStack.size - MAX_UNDO_HISTORY + 1)
        } else {
            undoStack
        }
        return copy(undoStack = trimmed + listOf(elements), redoStack = emptyList())
    }

    private fun allocateId(prefix: String): Pair<String, Int> {
        var cur = nextId
        val existing = elements.mapTo(HashSet(elements.size)) { it.id }
        while (true) {
            val candidate = "$prefix-$cur"
            cur++
            if (candidate !in existing) return candidate to cur
        }
    }

    fun addFreehandStroke(points: List<DrawingPoint>): BrulionDrawingDocumentState {
        val valid = points.filter { it.x.isFinite() && it.y.isFinite() }
        if (valid.isEmpty()) return this
        var minX = valid[0].x.toDouble()
        var minY = valid[0].y.toDouble()
        var maxX = minX
        var maxY = minY
        for (i in 1 until valid.size) {
            val px = valid[i].x.toDouble()
            val py = valid[i].y.toDouble()
            if (px < minX) minX = px
            if (py < minY) minY = py
            if (px > maxX) maxX = px
            if (py > maxY) maxY = py
        }
        val rel = valid.map { DrawingVectorPoint(it.x.toDouble() - minX, it.y.toDouble() - minY, 0.5) }
        val (id, nextCounter) = allocateId("stroke")
        val el = DrawingVectorElement(
            id = id,
            kind = DrawingElementKind.Freedraw,
            x = minX,
            y = minY,
            width = max(0.0, maxX - minX),
            height = max(0.0, maxY - minY),
            points = rel,
            strokeColor = strokeColor,
            backgroundColor = "transparent",
            strokeWidth = sanitizeStrokeWidth(strokeWidth),
        )
        return pushUndo().copy(
            elements = elements + el,
            selectedElementId = el.id,
            isDirty = true,
            nextId = nextCounter,
        )
    }

    fun addRect(x: Double, y: Double, width: Double, height: Double): BrulionDrawingDocumentState =
        addBoxShape(DrawingElementKind.Rectangle, "rect", x, y, width, height)

    fun addEllipse(x: Double, y: Double, width: Double, height: Double): BrulionDrawingDocumentState =
        addBoxShape(DrawingElementKind.Ellipse, "ellipse", x, y, width, height)

    private fun addBoxShape(
        kind: DrawingElementKind,
        prefix: String,
        x: Double,
        y: Double,
        width: Double,
        height: Double,
    ): BrulionDrawingDocumentState {
        if (!x.isFinite() || !y.isFinite() || !width.isFinite() || !height.isFinite()) return this
        val normX = if (width < 0.0) x + width else x
        val normY = if (height < 0.0) y + height else y
        val normW = max(4.0, abs(width))
        val normH = max(4.0, abs(height))
        val (id, nextCounter) = allocateId(prefix)
        val el = DrawingVectorElement(
            id = id,
            kind = kind,
            x = normX,
            y = normY,
            width = normW,
            height = normH,
            strokeColor = strokeColor,
            backgroundColor = fillColor,
            strokeWidth = sanitizeStrokeWidth(strokeWidth),
        )
        return pushUndo().copy(
            elements = elements + el,
            selectedElementId = el.id,
            isDirty = true,
            nextId = nextCounter,
        )
    }

    fun addArrow(x1: Double, y1: Double, x2: Double, y2: Double): BrulionDrawingDocumentState {
        if (!x1.isFinite() || !y1.isFinite() || !x2.isFinite() || !y2.isFinite()) return this
        val minX = minOf(x1, x2)
        val minY = minOf(y1, y2)
        val width = abs(x2 - x1)
        val height = abs(y2 - y1)
        val (id, nextCounter) = allocateId("arrow")
        val el = DrawingVectorElement(
            id = id,
            kind = DrawingElementKind.Arrow,
            x = minX,
            y = minY,
            width = width,
            height = height,
            points = listOf(
                DrawingVectorPoint(x1 - minX, y1 - minY, 0.5),
                DrawingVectorPoint(x2 - minX, y2 - minY, 0.5),
            ),
            strokeColor = strokeColor,
            backgroundColor = fillColor,
            strokeWidth = sanitizeStrokeWidth(strokeWidth),
        )
        return pushUndo().copy(
            elements = elements + el,
            selectedElementId = el.id,
            isDirty = true,
            nextId = nextCounter,
        )
    }

    fun addText(x: Double, y: Double, text: String): BrulionDrawingDocumentState {
        if (!x.isFinite() || !y.isFinite() || text.isBlank()) return this
        val (id, nextCounter) = allocateId("text")
        val estWidth = max(48.0, text.length * 9.0)
        val el = DrawingVectorElement(
            id = id,
            kind = DrawingElementKind.Text,
            x = x,
            y = y,
            width = estWidth,
            height = 24.0,
            strokeColor = strokeColor,
            backgroundColor = "transparent",
            strokeWidth = sanitizeStrokeWidth(strokeWidth),
            text = text,
        )
        return pushUndo().copy(
            elements = elements + el,
            selectedElementId = el.id,
            isDirty = true,
            nextId = nextCounter,
        )
    }

    fun selectAt(x: Double, y: Double): BrulionDrawingDocumentState {
        for (i in elements.indices.reversed()) {
            if (elements[i].hitTest(x, y)) {
                return copy(selectedElementId = elements[i].id)
            }
        }
        return copy(selectedElementId = null)
    }

    fun moveSelected(dx: Double, dy: Double): BrulionDrawingDocumentState {
        val selId = selectedElementId ?: return this
        if (!dx.isFinite() || !dy.isFinite()) return this
        val idx = elements.indexOfFirst { it.id == selId }
        if (idx < 0) return this
        val next = elements.toMutableList()
        val cur = next[idx]
        next[idx] = cur.copy(x = cur.x + dx, y = cur.y + dy)
        return pushUndo().copy(elements = next, isDirty = true)
    }

    fun deleteSelected(): BrulionDrawingDocumentState {
        val selId = selectedElementId ?: return this
        val idx = elements.indexOfFirst { it.id == selId }
        if (idx < 0) return this
        val next = elements.toMutableList()
        next.removeAt(idx)
        return pushUndo().copy(elements = next, selectedElementId = null, isDirty = true)
    }

    fun undo(): BrulionDrawingDocumentState {
        if (undoStack.isEmpty()) return this
        val prev = undoStack.last()
        val nextUndo = undoStack.dropLast(1)
        val nextRedo = redoStack + listOf(elements)
        val validSel = selectedElementId?.takeIf { id -> prev.any { it.id == id } }
        return copy(
            elements = prev,
            undoStack = nextUndo,
            redoStack = nextRedo,
            selectedElementId = validSel,
            isDirty = true,
        )
    }

    fun redo(): BrulionDrawingDocumentState {
        if (redoStack.isEmpty()) return this
        val next = redoStack.last()
        val nextRedo = redoStack.dropLast(1)
        val nextUndo = undoStack + listOf(elements)
        val validSel = selectedElementId?.takeIf { id -> next.any { it.id == id } }
        return copy(
            elements = next,
            undoStack = nextUndo,
            redoStack = nextRedo,
            selectedElementId = validSel,
            isDirty = true,
        )
    }

    fun clear(): BrulionDrawingDocumentState {
        if (elements.isEmpty()) return this
        return pushUndo().copy(elements = emptyList(), selectedElementId = null, isDirty = true)
    }

    fun serializeBrulionDrawingJson(): String = buildString(256 + elements.size * 160) {
        append("{\"version\":1,\"background\":\"")
        append(BrulionJson.escape(backgroundHex))
        append("\",\"elements\":[")
        elements.forEachIndexed { idx, el ->
            if (idx > 0) append(',')
            appendElementJson(this, el, excalidrawFormat = false)
        }
        append("]}")
    }

    fun serializeExcalidrawJson(): String = buildString(320 + elements.size * 192) {
        append("{\"type\":\"excalidraw\",\"version\":2,\"source\":\"brulion-android-compose\",\"elements\":[")
        elements.forEachIndexed { idx, el ->
            if (idx > 0) append(',')
            appendElementJson(this, el, excalidrawFormat = true)
        }
        append("],\"appState\":{\"viewBackgroundColor\":\"")
        append(BrulionJson.escape(backgroundHex))
        append("\"}}")
    }

    companion object {
        const val MAX_UNDO_HISTORY = 100

        fun sanitizeStrokeWidth(raw: Double): Double =
            if (raw.isFinite()) raw.coerceIn(0.5, 200.0) else 2.0

        private fun appendElementJson(out: StringBuilder, el: DrawingVectorElement, excalidrawFormat: Boolean) {
            out.append("{\"id\":\"").append(BrulionJson.escape(el.id))
            out.append("\",\"type\":\"").append(el.kind.wire)
            out.append("\",\"x\":").append(BrulionWave2PathSafety.formatFiniteDouble(el.x))
            out.append(",\"y\":").append(BrulionWave2PathSafety.formatFiniteDouble(el.y))
            out.append(",\"width\":").append(BrulionWave2PathSafety.formatFiniteDouble(el.width))
            out.append(",\"height\":").append(BrulionWave2PathSafety.formatFiniteDouble(el.height))
            out.append(",\"strokeColor\":\"").append(BrulionJson.escape(el.strokeColor))
            out.append("\",\"backgroundColor\":\"").append(BrulionJson.escape(el.backgroundColor))
            out.append("\",\"strokeWidth\":").append(BrulionWave2PathSafety.formatFiniteDouble(sanitizeStrokeWidth(el.strokeWidth)))
            out.append(",\"opacity\":").append(el.opacity.coerceIn(0, 100))
            out.append(",\"angle\":").append(BrulionWave2PathSafety.formatFiniteDouble(el.angle))
            if (excalidrawFormat) {
                out.append(",\"isDeleted\":false")
            }
            if (el.text.isNotEmpty() || el.kind == DrawingElementKind.Text) {
                out.append(",\"text\":\"").append(BrulionJson.escape(el.text)).append('"')
                if (excalidrawFormat) out.append(",\"fontSize\":16")
            }
            if (el.points.isNotEmpty()) {
                out.append(",\"points\":[")
                el.points.forEachIndexed { pIdx, pt ->
                    if (pIdx > 0) out.append(',')
                    if (excalidrawFormat) {
                        out.append('[')
                        out.append(BrulionWave2PathSafety.formatFiniteDouble(pt.x))
                        out.append(',')
                        out.append(BrulionWave2PathSafety.formatFiniteDouble(pt.y))
                        out.append(']')
                    } else {
                        out.append("{\"x\":").append(BrulionWave2PathSafety.formatFiniteDouble(pt.x))
                        out.append(",\"y\":").append(BrulionWave2PathSafety.formatFiniteDouble(pt.y))
                        out.append(",\"pressure\":").append(BrulionWave2PathSafety.formatFiniteDouble(pt.pressure.coerceIn(0.0, 1.0)))
                        out.append('}')
                    }
                }
                out.append(']')
            } else if (excalidrawFormat && (el.kind == DrawingElementKind.Line || el.kind == DrawingElementKind.Arrow)) {
                out.append(",\"points\":[[0,0],[")
                out.append(BrulionWave2PathSafety.formatFiniteDouble(el.width))
                out.append(',')
                out.append(BrulionWave2PathSafety.formatFiniteDouble(el.height))
                out.append("]]")
            }
            out.append('}')
        }

        /** Loads either Brulion `.drawing.json` v1 or Excalidraw v2 JSON cleanly. */
        fun loadFromJson(
            rawJson: String?,
            fallbackBackground: String = "#141417",
        ): Pair<BrulionDrawingDocumentState?, String> {
            if (rawJson.isNullOrBlank()) return null to "Drawing JSON is empty."
            val root = BrulionJson.unwrap(rawJson) as? BrulionJsonValue.Obj
                ?: return null to "Drawing JSON root must be an object."
            val bg = root.str("background")
                ?: root.obj("appState")?.str("viewBackgroundColor")
                ?: fallbackBackground
            val elementsArr = root.arr("elements")
            val loaded = mutableListOf<DrawingVectorElement>()
            var counter = 1
            for (item in elementsArr) {
                val obj = item as? BrulionJsonValue.Obj ?: continue
                if (obj.bool("isDeleted") == true) continue
                val kind = DrawingElementKind.fromWire(obj.str("type")) ?: continue
                val id = obj.str("id").orEmpty().ifBlank { "el-${counter++}" }
                val x = obj.double("x")?.takeIf { it.isFinite() } ?: 0.0
                val y = obj.double("y")?.takeIf { it.isFinite() } ?: 0.0
                val w = (obj.double("width")?.takeIf { it.isFinite() } ?: 0.0).coerceAtLeast(0.0)
                val h = (obj.double("height")?.takeIf { it.isFinite() } ?: 0.0).coerceAtLeast(0.0)
                val sw = sanitizeStrokeWidth(obj.double("strokeWidth") ?: 2.0)
                val opacity = (obj.double("opacity")?.takeIf { it.isFinite() } ?: 100.0).roundToInt().coerceIn(0, 100)
                val angle = obj.double("angle")?.takeIf { it.isFinite() } ?: 0.0
                val strokeColor = obj.str("strokeColor").orEmpty().ifBlank { "#ededf0" }
                val fillColor = obj.str("backgroundColor").orEmpty().ifBlank { "transparent" }
                val text = obj.str("text").orEmpty()

                val pts = mutableListOf<DrawingVectorPoint>()
                for (p in obj.arr("points")) {
                    when (p) {
                        is BrulionJsonValue.Arr -> if (p.items.size >= 2) {
                            val px = (p.items[0] as? BrulionJsonValue.Num)?.doubleValue
                            val py = (p.items[1] as? BrulionJsonValue.Num)?.doubleValue
                            if (px != null && py != null && px.isFinite() && py.isFinite()) {
                                pts.add(DrawingVectorPoint(px, py, 0.5))
                            }
                        }
                        is BrulionJsonValue.Obj -> {
                            val px = p.double("x")?.takeIf { it.isFinite() } ?: 0.0
                            val py = p.double("y")?.takeIf { it.isFinite() } ?: 0.0
                            val pr = (p.double("pressure")?.takeIf { it.isFinite() } ?: 0.5).coerceIn(0.0, 1.0)
                            pts.add(DrawingVectorPoint(px, py, pr))
                        }
                        else -> Unit
                    }
                }
                if (kind == DrawingElementKind.Freedraw && pts.isEmpty()) {
                    pts.add(DrawingVectorPoint(0.0, 0.0, 0.5))
                } else if ((kind == DrawingElementKind.Line || kind == DrawingElementKind.Arrow) && pts.size < 2) {
                    pts.clear()
                    pts.add(DrawingVectorPoint(0.0, 0.0, 0.5))
                    pts.add(DrawingVectorPoint(w, h, 0.5))
                }
                loaded.add(
                    DrawingVectorElement(
                        id = id,
                        kind = kind,
                        x = x,
                        y = y,
                        width = w,
                        height = h,
                        points = pts,
                        strokeColor = strokeColor,
                        backgroundColor = fillColor,
                        strokeWidth = sw,
                        opacity = opacity,
                        text = text,
                        angle = angle,
                    ),
                )
            }
            return BrulionDrawingDocumentState(
                elements = loaded,
                backgroundHex = bg,
                selectedElementId = null,
                isDirty = false,
                nextId = loaded.size + 1,
            ) to ""
        }
    }
}

// =============================================================================
// Code Mode Git-Diff Viewer & Host-Wired PTY Models
// =============================================================================

enum class DiffLineKind {
    Context,
    Added,
    Removed,
    HunkHeader,
    FileHeader,
    Meta,
}

data class DiffLine(
    val kind: DiffLineKind,
    val oldLine: Int?,
    val newLine: Int?,
    val prefix: String,
    val text: String,
)

data class DiffHunk(
    val header: String,
    val oldStart: Int,
    val oldCount: Int,
    val newStart: Int,
    val newCount: Int,
    val lines: List<DiffLine>,
)

data class DiffFile(
    val oldPath: String,
    val newPath: String,
    val status: String,
    val additions: Int,
    val deletions: Int,
    val hunks: List<DiffHunk>,
    val allLines: List<DiffLine>,
) {
    val displayPath: String
        get() = if (newPath.isNotBlank() && newPath != "/dev/null") newPath else oldPath

    val statsLabel: String
        get() = "+$additions −$deletions"
}

object BrulionGitDiffParser {
    fun parse(unifiedDiff: String?): List<DiffFile> {
        if (unifiedDiff.isNullOrBlank()) return emptyList()
        var text = unifiedDiff
        if (text.trimStart().startsWith('{')) {
            val obj = BrulionJson.unwrap(text) as? BrulionJsonValue.Obj
            val extracted = obj?.str("diff", "patch")
            if (extracted != null) text = extracted
        }
        val rawLines = text.replace("\r\n", "\n").replace('\r', '\n').split('\n')

        val files = mutableListOf<DiffFile>()
        var oldPath = ""
        var newPath = ""
        var status = "modified"
        var additions = 0
        var deletions = 0
        val hunks = mutableListOf<DiffHunk>()
        val allLines = mutableListOf<DiffLine>()
        var currentHunkLines: MutableList<DiffLine>? = null
        var currentHunkHeader = ""
        var hOldStart = 0
        var hOldCount = 0
        var hNewStart = 0
        var hNewCount = 0
        var curOld = 0
        var curNew = 0
        var inFile = false

        fun flushHunk() {
            val hk = currentHunkLines ?: return
            hunks.add(DiffHunk(currentHunkHeader, hOldStart, hOldCount, hNewStart, hNewCount, hk.toList()))
            currentHunkLines = null
        }

        fun flushFile() {
            flushHunk()
            if (inFile && (oldPath.isNotBlank() || newPath.isNotBlank() || allLines.isNotEmpty())) {
                files.add(
                    DiffFile(
                        oldPath = oldPath,
                        newPath = newPath,
                        status = status,
                        additions = additions,
                        deletions = deletions,
                        hunks = hunks.toList(),
                        allLines = allLines.toList(),
                    ),
                )
            }
            oldPath = ""
            newPath = ""
            status = "modified"
            additions = 0
            deletions = 0
            hunks.clear()
            allLines.clear()
            inFile = false
        }

        for (line in rawLines) {
            when {
                line.startsWith("diff --git ") -> {
                    flushFile()
                    inFile = true
                    val (o, n) = parseDiffGitHeader(line)
                    oldPath = o
                    newPath = n
                    allLines.add(DiffLine(DiffLineKind.FileHeader, null, null, "", line))
                }
                line.startsWith("new file mode") -> {
                    inFile = true
                    status = "added"
                    allLines.add(DiffLine(DiffLineKind.Meta, null, null, "", line))
                }
                line.startsWith("deleted file mode") -> {
                    inFile = true
                    status = "deleted"
                    allLines.add(DiffLine(DiffLineKind.Meta, null, null, "", line))
                }
                line.startsWith("--- ") -> {
                    if (!inFile && currentHunkLines == null) inFile = true
                    val p = line.substring(4).trim().removePrefix("a/")
                    if (oldPath.isBlank()) oldPath = p
                    if (p == "/dev/null") status = "added"
                    allLines.add(DiffLine(DiffLineKind.Meta, null, null, "", line))
                }
                line.startsWith("+++ ") -> {
                    inFile = true
                    val p = line.substring(4).trim().removePrefix("b/")
                    if (newPath.isBlank()) newPath = p
                    if (p == "/dev/null") status = "deleted"
                    allLines.add(DiffLine(DiffLineKind.Meta, null, null, "", line))
                }
                line.startsWith("@@ ") -> {
                    flushHunk()
                    inFile = true
                    currentHunkHeader = line
                    val parsed = parseHunkHeader(line)
                    hOldStart = parsed.oldStart
                    hOldCount = parsed.oldCount
                    hNewStart = parsed.newStart
                    hNewCount = parsed.newCount
                    curOld = hOldStart
                    curNew = hNewStart
                    currentHunkLines = mutableListOf()
                    allLines.add(DiffLine(DiffLineKind.HunkHeader, null, null, "", line))
                }
                currentHunkLines != null -> {
                    val hk = currentHunkLines!!
                    when {
                        line.startsWith("+") -> {
                            val dl = DiffLine(DiffLineKind.Added, null, curNew++, "+", line.substring(1))
                            hk.add(dl)
                            allLines.add(dl)
                            additions++
                        }
                        line.startsWith("-") -> {
                            val dl = DiffLine(DiffLineKind.Removed, curOld++, null, "-", line.substring(1))
                            hk.add(dl)
                            allLines.add(dl)
                            deletions++
                        }
                        line.startsWith(" ") -> {
                            val dl = DiffLine(DiffLineKind.Context, curOld++, curNew++, " ", line.substring(1))
                            hk.add(dl)
                            allLines.add(dl)
                        }
                        line.startsWith("\\") -> {
                            val dl = DiffLine(DiffLineKind.Meta, null, null, "", line)
                            hk.add(dl)
                            allLines.add(dl)
                        }
                    }
                }
                inFile && (line.startsWith("Binary files ") || line.startsWith("index ")) -> {
                    allLines.add(DiffLine(DiffLineKind.Meta, null, null, "", line))
                }
            }
        }
        flushFile()
        return files
    }

    private data class HunkRange(val oldStart: Int, val oldCount: Int, val newStart: Int, val newCount: Int)

    private fun parseDiffGitHeader(line: String): Pair<String, String> {
        val rest = line.removePrefix("diff --git ").trim()
        val split = rest.indexOf(" b/")
        return if (split > 0) {
            rest.substring(0, split).trim().removePrefix("a/") to rest.substring(split + 3).trim()
        } else {
            rest to rest
        }
    }

    private fun parseHunkHeader(header: String): HunkRange {
        val firstAt = header.indexOf("@@")
        val secondAt = if (firstAt >= 0) header.indexOf("@@", firstAt + 2) else -1
        if (firstAt < 0 || secondAt <= firstAt) return HunkRange(1, 0, 1, 0)
        val rangePart = header.substring(firstAt + 2, secondAt).trim()
        val parts = rangePart.split(' ').filter { it.isNotBlank() }
        val (os, oc) = if (parts.isNotEmpty()) parseRange(parts[0], '-') else 1 to 0
        val (ns, nc) = if (parts.size >= 2) parseRange(parts[1], '+') else 1 to 0
        return HunkRange(os, oc, ns, nc)
    }

    private fun parseRange(token: String, sign: Char): Pair<Int, Int> {
        val stripped = if (token.startsWith(sign)) token.substring(1) else token
        val comma = stripped.indexOf(',')
        if (comma < 0) {
            return (stripped.toIntOrNull() ?: 1) to 1
        }
        val st = stripped.substring(0, comma).toIntOrNull() ?: 1
        val ct = stripped.substring(comma + 1).toIntOrNull() ?: 0
        return st to ct
    }
}

enum class PtySessionState {
    Closed,
    Open,
    Unavailable,
    Error,
}

data class PtyOutputLine(
    val seq: Long,
    val stream: String,
    val text: String,
) {
    val formattedLine: String
        get() = if (stream.isBlank() || stream == "stdout") text else "[$stream] $text"
}

object BrulionWave2Errors {
    fun formatPtyError(code: String, rawMessage: String, locale: MobileLocale): String = when (code) {
        "host_pty_required", "host_process_runtime_required" -> BrulionMobileI18n.t(locale, "pty.err_host_required")
        "pty_not_open" -> BrulionMobileI18n.t(locale, "pty.err_not_open")
        else -> if (rawMessage.isBlank()) {
            "${BrulionMobileI18n.t(locale, "pty.err_generic")} ($code)"
        } else {
            "$rawMessage ($code)"
        }
    }

    fun formatExtensionError(code: String, rawMessage: String, locale: MobileLocale): String = when (code) {
        "host_sandbox_vm_required" -> BrulionMobileI18n.t(locale, "ext.err_sandbox_required")
        "view_tree_max_depth_exceeded" -> BrulionMobileI18n.t(locale, "ext.err_max_depth")
        "view_tree_max_nodes_exceeded" -> BrulionMobileI18n.t(locale, "ext.err_max_nodes")
        "view_tree_max_children_exceeded" -> BrulionMobileI18n.t(locale, "ext.err_max_children")
        "view_tree_unsafe_link" -> BrulionMobileI18n.t(locale, "ext.err_unsafe_link")
        else -> if (rawMessage.isBlank()) {
            "${BrulionMobileI18n.t(locale, "ext.err_view_generic")} ($code)"
        } else {
            "$rawMessage ($code)"
        }
    }

    fun formatCanvasSaveError(rawMessage: String, locale: MobileLocale): String {
        val base = BrulionMobileI18n.t(locale, "canvas.save_failed")
        return if (rawMessage.isBlank()) base else "$base ($rawMessage)"
    }

    fun formatUnsafeLinkError(target: String, locale: MobileLocale): String =
        "${BrulionMobileI18n.t(locale, "canvas.unsafe_link")}: $target"
}
