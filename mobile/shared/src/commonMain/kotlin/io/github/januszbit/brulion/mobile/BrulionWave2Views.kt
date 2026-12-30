package io.github.januszbit.brulion.mobile

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Checkbox
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

// =============================================================================
// Interactive Canvas Board
// =============================================================================

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun InteractiveCanvasBoardCard(
    controller: BrulionMobileController,
    state: MobileUiState,
) {
    val p = LocalBrulionPalette.current
    val loc = state.locale
    val doc = state.activeCanvasDoc
    val vp = state.canvasViewport
    val selectedNode = doc?.nodes?.firstOrNull { it.id == state.selectedCanvasNodeId }

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
            .background(p.layer2)
            .padding(12.dp)
            .testTag("canvas-interactive-board"),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = BrulionMobileI18n.t(loc, "canvas.board_heading"),
                color = p.ink,
                style = MaterialTheme.typography.titleMedium,
                modifier = Modifier.weight(1f).semantics { heading() },
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                DomainBadge(vp.zoomLabel, p.layer3, p.inkMuted)
                if (state.canvasDirty) {
                    DomainBadge(
                        text = BrulionMobileI18n.t(loc, "canvas.dirty"),
                        background = p.amberTint,
                        foreground = p.amber,
                    )
                }
            }
        }

        if (state.canvasError.isNotBlank()) {
            DomainErrorCard(state.canvasError)
        }
        if (state.canvasStatus.isNotBlank()) {
            Text(
                text = state.canvasStatus,
                color = p.green,
                style = MaterialTheme.typography.labelSmall,
                modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
            )
        }

        // Viewport zoom/pan/reset/save toolbar
        FlowRow(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            CompactActionButton(
                label = BrulionMobileI18n.t(loc, "canvas.zoom_out"),
                primary = false,
                modifier = Modifier.testTag("canvas-zoom-out"),
            ) { controller.canvasZoomBy(-BrulionViewportState.ZOOM_STEP) }
            CompactActionButton(
                label = BrulionMobileI18n.t(loc, "canvas.zoom_in"),
                primary = false,
                modifier = Modifier.testTag("canvas-zoom-in"),
            ) { controller.canvasZoomBy(BrulionViewportState.ZOOM_STEP) }
            CompactActionButton(
                label = BrulionMobileI18n.t(loc, "canvas.reset_view"),
                primary = false,
                modifier = Modifier.testTag("canvas-reset-view"),
            ) { controller.canvasResetViewport() }
            if (doc != null) {
                CompactActionButton(
                    label = BrulionMobileI18n.t(loc, "canvas.save"),
                    primary = state.canvasDirty,
                    modifier = Modifier.testTag("canvas-save-board"),
                ) { controller.saveActiveCanvas() }
            }
        }

        // Interactive viewport surface
        val canvasDesc = "${BrulionMobileI18n.t(loc, "a11y.canvas_surface")} (${doc?.nodes?.size ?: 0})"
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(220.dp)
                .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
                .background(p.ground)
                .border(1.dp, p.borderStrong, RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
                .testTag("canvas-viewport-surface")
                .semantics { contentDescription = canvasDesc }
                .pointerInput(doc, vp) {
                    detectTapGestures { offset ->
                        controller.hitTestCanvasNode(offset.x.toDouble(), offset.y.toDouble())
                    }
                }
                .pointerInput(state.selectedCanvasNodeId) {
                    detectDragGestures { change, dragAmount ->
                        change.consume()
                        if (state.selectedCanvasNodeId != null) {
                            controller.moveSelectedCanvasNode(
                                dragAmount.x.toDouble() / vp.zoom,
                                dragAmount.y.toDouble() / vp.zoom,
                            )
                        } else {
                            controller.canvasPanBy(dragAmount.x.toDouble(), dragAmount.y.toDouble())
                        }
                    }
                },
        ) {
            if (doc == null || doc.nodes.isEmpty()) {
                Box(Modifier.fillMaxSize().padding(16.dp), contentAlignment = Alignment.Center) {
                    Text(
                        text = BrulionMobileI18n.t(loc, "canvas.empty_board"),
                        color = p.inkFaint,
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
            } else {
                Canvas(modifier = Modifier.fillMaxSize()) {
                    val nodeMap = doc.nodes.associateBy { it.id }
                    for (edge in doc.edges) {
                        val from = nodeMap[edge.fromNode] ?: continue
                        val to = nodeMap[edge.toNode] ?: continue
                        val (x1, y1) = vp.worldToScreen(from.x + from.width / 2.0, from.y + from.height / 2.0)
                        val (x2, y2) = vp.worldToScreen(to.x + to.width / 2.0, to.y + to.height / 2.0)
                        drawLine(
                            color = p.borderStrong,
                            start = Offset(x1.toFloat(), y1.toFloat()),
                            end = Offset(x2.toFloat(), y2.toFloat()),
                            strokeWidth = 2f,
                        )
                    }
                    for (node in doc.nodes) {
                        val (sx, sy) = vp.worldToScreen(node.x, node.y)
                        val sw = (node.width * vp.zoom).toFloat().coerceAtLeast(24f)
                        val sh = (node.height * vp.zoom).toFloat().coerceAtLeast(18f)
                        val isSel = node.id == state.selectedCanvasNodeId
                        val fill = when (node.kind) {
                            CanvasNodeKind.Group -> p.layer1
                            CanvasNodeKind.File -> p.violetTint
                            CanvasNodeKind.Link -> p.layer3
                            CanvasNodeKind.Text -> p.layer2
                        }
                        val stroke = if (isSel) p.coral else p.borderStrong
                        drawRoundRect(
                            color = fill,
                            topLeft = Offset(sx.toFloat(), sy.toFloat()),
                            size = Size(sw, sh),
                        )
                        drawRoundRect(
                            color = stroke,
                            topLeft = Offset(sx.toFloat(), sy.toFloat()),
                            size = Size(sw, sh),
                            style = Stroke(width = if (isSel) 3f else 1.5f),
                        )
                    }
                }
            }
        }

        // Accessible node chips & actions (ensures TalkBack users can navigate every node)
        if (doc != null && doc.nodes.isNotEmpty()) {
            FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                doc.nodes.forEach { node ->
                    val isSel = node.id == state.selectedCanvasNodeId
                    val safeTag = BrulionWave2PathSafety.sanitizeId(node.id)
                    Box(
                        modifier = Modifier
                            .defaultMinSize(minHeight = BrulionMobileMetrics.MinTouchTarget)
                            .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusSm))
                            .background(if (isSel) p.coralTint else p.layer3)
                            .border(1.dp, if (isSel) p.coral else p.borderSubtle, RoundedCornerShape(BrulionMobileMetrics.RadiusSm))
                            .testTag("canvas-node-$safeTag")
                            .semantics {
                                selected = isSel
                                role = Role.Button
                            }
                            .clickable(role = Role.Button) { controller.selectCanvasNode(node.id) }
                            .padding(horizontal = 10.dp, vertical = 6.dp),
                        contentAlignment = Alignment.Center,
                    ) {
                        Text(
                            text = node.displayLabel,
                            color = if (isSel) p.coralText else p.ink,
                            style = MaterialTheme.typography.labelMedium,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            }
        }

        if (selectedNode != null) {
            FlowRow(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                CompactActionButton(
                    label = BrulionMobileI18n.t(loc, "canvas.activate_node"),
                    primary = true,
                    modifier = Modifier.testTag("canvas-activate-selected"),
                ) { controller.activateCanvasNode(selectedNode.id) }
                CompactActionButton(
                    label = BrulionMobileI18n.t(loc, "canvas.move_node"),
                    primary = false,
                    modifier = Modifier.testTag("canvas-move-selected"),
                ) { controller.moveSelectedCanvasNode(24.0, 16.0) }
                CompactActionButton(
                    label = BrulionMobileI18n.t(loc, "canvas.delete_node"),
                    primary = false,
                    modifier = Modifier.testTag("canvas-delete-selected"),
                ) { controller.deleteSelectedCanvasNode() }
            }
        }

        // Add node controls
        FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            CanvasNodeKind.entries.forEach { kind ->
                val isSel = state.canvasNewNodeKind == kind
                val label = BrulionMobileI18n.t(loc, "canvas.kind_${kind.wire}")
                Box(
                    modifier = Modifier
                        .defaultMinSize(minHeight = BrulionMobileMetrics.MinTouchTarget)
                        .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusSm))
                        .background(if (isSel) p.coral else p.layer3)
                        .testTag("canvas-kind-${kind.wire}")
                        .semantics {
                            selected = isSel
                            role = Role.Tab
                        }
                        .clickable(role = Role.Tab) { controller.selectCanvasNewNodeKind(kind) }
                        .padding(horizontal = 10.dp),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        text = label,
                        color = if (isSel) p.onCoral else p.ink,
                        style = MaterialTheme.typography.labelMedium,
                    )
                }
            }
        }
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            DomainTextField(
                value = state.canvasNewNodeText,
                onValueChange = controller::updateCanvasNewNodeText,
                placeholder = BrulionMobileI18n.t(loc, "canvas.add_node_placeholder"),
                accessibilityLabel = BrulionMobileI18n.t(loc, "canvas.add_node_placeholder"),
                modifier = Modifier.weight(1f).testTag("canvas-add-node-input"),
            )
            CompactActionButton(
                label = BrulionMobileI18n.t(loc, "canvas.add_node"),
                primary = true,
                modifier = Modifier.testTag("canvas-add-node-button"),
            ) { controller.addCanvasNode() }
        }
    }
}

// =============================================================================
// Interactive Knowledge Graph Viewport
// =============================================================================

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun InteractiveGraphBoardCard(
    controller: BrulionMobileController,
    state: MobileUiState,
    onOpenPage: (String) -> Unit,
) {
    val p = LocalBrulionPalette.current
    val loc = state.locale
    val effectiveGraph = if (state.graphData.nodes.isNotEmpty()) {
        state.graphData
    } else {
        BrulionGraphLayout.fromPagesFallback(state.pages)
    }
    val nodes = if (state.graphLayoutNodes.isNotEmpty()) {
        state.graphLayoutNodes
    } else {
        BrulionGraphLayout.computeRadialLayout(effectiveGraph)
    }
    val vp = state.graphViewport
    val selectedNode = nodes.firstOrNull { it.id == state.selectedGraphNodeId }

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
            .background(p.layer2)
            .padding(12.dp)
            .testTag("graph-interactive-board"),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = BrulionMobileI18n.t(loc, "graph.board_heading"),
                color = p.ink,
                style = MaterialTheme.typography.titleMedium,
                modifier = Modifier.weight(1f).semantics { heading() },
            )
            DomainBadge(vp.zoomLabel, p.layer3, p.inkMuted)
        }

        if (state.graphError.isNotBlank()) {
            DomainErrorCard(state.graphError)
        }

        FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            CompactActionButton(
                label = BrulionMobileI18n.t(loc, "canvas.zoom_out"),
                primary = false,
                modifier = Modifier.testTag("graph-zoom-out"),
            ) { controller.graphZoomBy(-BrulionViewportState.ZOOM_STEP) }
            CompactActionButton(
                label = BrulionMobileI18n.t(loc, "canvas.zoom_in"),
                primary = false,
                modifier = Modifier.testTag("graph-zoom-in"),
            ) { controller.graphZoomBy(BrulionViewportState.ZOOM_STEP) }
            CompactActionButton(
                label = BrulionMobileI18n.t(loc, "canvas.reset_view"),
                primary = false,
                modifier = Modifier.testTag("graph-reset-view"),
            ) { controller.graphResetViewport() }
            if (selectedNode != null) {
                CompactActionButton(
                    label = BrulionMobileI18n.t(loc, "graph.open_selected"),
                    primary = true,
                    modifier = Modifier.testTag("graph-open-selected"),
                ) {
                    val res = controller.activateGraphNode(selectedNode.id)
                    if (res.ok) onOpenPage(selectedNode.id)
                }
            }
        }

        val graphDesc = "${BrulionMobileI18n.t(loc, "a11y.graph_surface")} (${nodes.size})"
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(210.dp)
                .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
                .background(p.ground)
                .border(1.dp, p.borderStrong, RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
                .testTag("graph-viewport-surface")
                .semantics { contentDescription = graphDesc }
                .pointerInput(nodes, vp) {
                    detectTapGestures { offset ->
                        controller.hitTestGraphNode(offset.x.toDouble(), offset.y.toDouble())
                    }
                }
                .pointerInput(Unit) {
                    detectDragGestures { change, dragAmount ->
                        change.consume()
                        controller.graphPanBy(dragAmount.x.toDouble(), dragAmount.y.toDouble())
                    }
                },
        ) {
            if (nodes.isEmpty()) {
                Box(Modifier.fillMaxSize().padding(16.dp), contentAlignment = Alignment.Center) {
                    Text(
                        text = BrulionMobileI18n.t(loc, "graph.empty_board"),
                        color = p.inkFaint,
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
            } else {
                Canvas(modifier = Modifier.fillMaxSize()) {
                    val layoutById = nodes.associateBy { it.id }
                    for (edge in effectiveGraph.edges) {
                        val a = layoutById[edge.source] ?: continue
                        val b = layoutById[edge.target] ?: continue
                        val (x1, y1) = vp.worldToScreen(a.x, a.y)
                        val (x2, y2) = vp.worldToScreen(b.x, b.y)
                        drawLine(
                            color = p.borderStrong,
                            start = Offset(x1.toFloat(), y1.toFloat()),
                            end = Offset(x2.toFloat(), y2.toFloat()),
                            strokeWidth = 1.5f,
                        )
                    }
                    for (node in nodes) {
                        val (sx, sy) = vp.worldToScreen(node.x, node.y)
                        val isSel = node.id == state.selectedGraphNodeId
                        val r = ((10.0 + node.degree.coerceAtMost(8) * 1.5) * vp.zoom).toFloat().coerceIn(7f, 28f)
                        drawCircle(
                            color = if (isSel) p.coral else p.linkBlue,
                            radius = r,
                            center = Offset(sx.toFloat(), sy.toFloat()),
                        )
                        if (isSel) {
                            drawCircle(
                                color = p.ink,
                                radius = r + 3f,
                                center = Offset(sx.toFloat(), sy.toFloat()),
                                style = Stroke(width = 2f),
                            )
                        }
                    }
                }
            }
        }
    }
}

// =============================================================================
// Declarative Extension ViewTree Renderer
// =============================================================================

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun ExtensionViewTreeSection(
    controller: BrulionMobileController,
    state: MobileUiState,
) {
    val p = LocalBrulionPalette.current
    val loc = state.locale

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
            .background(p.layer2)
            .padding(14.dp)
            .testTag("ext-viewtree-section"),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(
            text = BrulionMobileI18n.t(loc, "ext.view_heading"),
            color = p.ink,
            style = MaterialTheme.typography.titleMedium,
            modifier = Modifier.semantics { heading() },
        )

        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            DomainTextField(
                value = state.activeExtensionViewId,
                onValueChange = controller::updateExtensionViewIdInput,
                placeholder = BrulionMobileI18n.t(loc, "ext.view_id_placeholder"),
                accessibilityLabel = BrulionMobileI18n.t(loc, "ext.view_id_placeholder"),
                modifier = Modifier.weight(1f).testTag("ext-view-id-input"),
            )
            CompactActionButton(
                label = BrulionMobileI18n.t(loc, "ext.render_view"),
                primary = true,
                modifier = Modifier.testTag("ext-render-view-button"),
            ) {
                controller.renderExtensionView()
            }
        }

        if (state.extensionViewError.isNotBlank()) {
            DomainErrorCard(state.extensionViewError)
        }
        if (state.extensionViewStatus.isNotBlank()) {
            Text(
                text = state.extensionViewStatus,
                color = p.inkMuted,
                style = MaterialTheme.typography.labelSmall,
                modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
            )
        }

        if (state.extensionViewNodes.isEmpty()) {
            DomainEmptyCard(BrulionMobileI18n.t(loc, "ext.view_empty"))
            return@Column
        }

        if (state.extensionViewTitle.isNotBlank()) {
            Text(
                text = state.extensionViewTitle,
                color = p.ink,
                style = MaterialTheme.typography.titleSmall,
                modifier = Modifier.semantics { heading() },
            )
        }

        state.extensionViewNodes.forEach { node ->
            val indent = (node.depth.coerceIn(0, 6) * 10).dp
            val tag = "ext-node-${BrulionWave2PathSafety.sanitizeId(node.id)}"
            Box(modifier = Modifier.fillMaxWidth().padding(start = indent)) {
                when (node.kind) {
                    ExtensionViewTreeNodeKind.Divider -> HorizontalDivider(color = p.borderSubtle)
                    ExtensionViewTreeNodeKind.Heading -> Text(
                        text = node.displayLabel,
                        color = p.ink,
                        style = MaterialTheme.typography.titleSmall,
                        modifier = Modifier.testTag(tag).semantics { heading() },
                    )
                    ExtensionViewTreeNodeKind.Badge -> DomainBadge(
                        text = node.displayLabel,
                        background = if (node.tone == "danger") p.crimsonTint else p.violetTint,
                        foreground = if (node.tone == "danger") p.crimsonText else p.violet,
                    )
                    ExtensionViewTreeNodeKind.Progress -> {
                        val ratio = if (node.numericMax > 0.0) {
                            (node.numericValue / node.numericMax).toFloat().coerceIn(0f, 1f)
                        } else {
                            0f
                        }
                        Column(modifier = Modifier.fillMaxWidth().testTag(tag), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                            Text(node.displayLabel, color = p.inkMuted, style = MaterialTheme.typography.labelSmall)
                            LinearProgressIndicator(
                                progress = { ratio },
                                color = p.coral,
                                trackColor = p.layer3,
                                modifier = Modifier.fillMaxWidth(),
                            )
                        }
                    }
                    ExtensionViewTreeNodeKind.Button -> CompactActionButton(
                        label = node.displayLabel,
                        primary = node.tone == "primary",
                        modifier = Modifier.testTag(tag),
                    ) {
                        val cmd = node.actionId.ifBlank { node.id }
                        controller.invokeExtensionViewAction(node.extId, cmd)
                    }
                    ExtensionViewTreeNodeKind.Open -> CompactActionButton(
                        label = node.displayLabel,
                        primary = false,
                        modifier = Modifier.testTag(tag),
                    ) {
                        controller.activateExtensionViewLink(node.target)
                    }
                    ExtensionViewTreeNodeKind.Link -> CompactActionButton(
                        label = node.displayLabel,
                        primary = false,
                        modifier = Modifier.testTag(tag),
                    ) {
                        controller.activateExtensionViewLink(node.target)
                    }
                    ExtensionViewTreeNodeKind.Input -> {
                        val currentVal = state.extensionViewInputs[node.id] ?: node.value
                        DomainTextField(
                            value = currentVal,
                            onValueChange = { controller.setExtensionViewInput(node.id, it) },
                            placeholder = node.placeholder.ifBlank { node.displayLabel },
                            accessibilityLabel = node.displayLabel.ifBlank { node.id },
                            modifier = Modifier.fillMaxWidth().testTag(tag),
                        )
                    }
                    ExtensionViewTreeNodeKind.Toggle, ExtensionViewTreeNodeKind.Check -> {
                        val checked = state.extensionViewToggles[node.id] ?: node.checked
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .defaultMinSize(minHeight = BrulionMobileMetrics.MinTouchTarget)
                                .testTag(tag)
                                .clickable(role = Role.Checkbox) {
                                    controller.toggleExtensionViewControl(node.id, !checked)
                                },
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            Checkbox(
                                checked = checked,
                                onCheckedChange = { controller.toggleExtensionViewControl(node.id, it) },
                                modifier = Modifier.semantics {
                                    contentDescription = node.displayLabel.ifBlank { node.id }
                                },
                            )
                            Text(node.displayLabel, color = p.ink, style = MaterialTheme.typography.bodyMedium)
                        }
                    }
                    ExtensionViewTreeNodeKind.Empty -> DomainEmptyCard(node.displayLabel)
                    else -> Text(
                        text = node.displayLabel,
                        color = p.inkMuted,
                        style = MaterialTheme.typography.bodyMedium,
                        modifier = Modifier.testTag(tag),
                    )
                }
            }
        }
    }
}

// =============================================================================
// Code Mode Git-Diff Viewer
// =============================================================================

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun CodeDiffViewerCard(
    controller: BrulionMobileController,
    state: MobileUiState,
) {
    val p = LocalBrulionPalette.current
    val f = LocalBrulionFonts.current
    val loc = state.locale
    val activeFile = state.codeDiffFiles.firstOrNull { it.displayPath == state.selectedCodeDiffPath }
        ?: state.codeDiffFiles.firstOrNull()

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
            .background(p.layer2)
            .padding(14.dp)
            .testTag("code-diff-viewer"),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = BrulionMobileI18n.t(loc, "code.diff_heading"),
                color = p.ink,
                style = MaterialTheme.typography.titleMedium,
                modifier = Modifier.weight(1f).semantics { heading() },
            )
            if (state.codeDiffStatus.isNotBlank()) {
                DomainBadge(state.codeDiffStatus, p.layer3, p.inkMuted)
            }
        }

        if (state.codeDiffError.isNotBlank()) {
            DomainErrorCard(state.codeDiffError)
        }

        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            DomainTextField(
                value = state.codeDiffInput,
                onValueChange = controller::updateCodeDiffInput,
                placeholder = BrulionMobileI18n.t(loc, "code.diff_paste_placeholder"),
                accessibilityLabel = BrulionMobileI18n.t(loc, "code.diff_paste_placeholder"),
                modifier = Modifier.weight(1f).testTag("code-diff-input"),
            )
            CompactActionButton(
                label = BrulionMobileI18n.t(loc, "code.diff_load"),
                primary = true,
                modifier = Modifier.testTag("code-diff-load-button"),
            ) { controller.loadCodeDiff() }
        }

        if (state.codeDiffFiles.isEmpty()) {
            DomainEmptyCard(BrulionMobileI18n.t(loc, "code.diff_empty"))
            return@Column
        }

        // File switcher
        FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            state.codeDiffFiles.forEachIndexed { idx, file ->
                val isSel = file.displayPath == activeFile?.displayPath
                Box(
                    modifier = Modifier
                        .defaultMinSize(minHeight = BrulionMobileMetrics.MinTouchTarget)
                        .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusSm))
                        .background(if (isSel) p.coralTint else p.layer3)
                        .border(1.dp, if (isSel) p.coral else p.borderSubtle, RoundedCornerShape(BrulionMobileMetrics.RadiusSm))
                        .testTag("code-diff-file-$idx")
                        .semantics {
                            selected = isSel
                            role = Role.Tab
                        }
                        .clickable(role = Role.Tab) { controller.selectCodeDiffFile(file.displayPath) }
                        .padding(horizontal = 10.dp, vertical = 6.dp),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        text = "${file.displayPath} (${file.statsLabel})",
                        color = if (isSel) p.coralText else p.ink,
                        style = MaterialTheme.typography.labelMedium,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
            CompactActionButton(
                label = BrulionMobileI18n.t(loc, "code.diff_clear"),
                primary = false,
                modifier = Modifier.testTag("code-diff-clear-button"),
            ) { controller.clearCodeDiff() }
        }

        if (activeFile != null) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusSm))
                    .background(p.ground)
                    .border(1.dp, p.borderSubtle, RoundedCornerShape(BrulionMobileMetrics.RadiusSm))
                    .horizontalScroll(rememberScrollState())
                    .padding(vertical = 6.dp)
                    .testTag("code-diff-lines"),
            ) {
                activeFile.allLines.forEach { dl ->
                    val bg = when (dl.kind) {
                        DiffLineKind.Added -> p.greenTint
                        DiffLineKind.Removed -> p.crimsonTint
                        DiffLineKind.HunkHeader -> p.violetTint
                        else -> Color.Transparent
                    }
                    val fg = when (dl.kind) {
                        DiffLineKind.Added -> p.green
                        DiffLineKind.Removed -> p.crimsonText
                        DiffLineKind.HunkHeader -> p.violet
                        DiffLineKind.FileHeader, DiffLineKind.Meta -> p.inkFaint
                        DiffLineKind.Context -> p.ink
                    }
                    val oldTxt = dl.oldLine?.toString()?.padStart(3) ?: "   "
                    val newTxt = dl.newLine?.toString()?.padStart(3) ?: "   "
                    val lineText = if (dl.kind == DiffLineKind.HunkHeader || dl.kind == DiffLineKind.FileHeader || dl.kind == DiffLineKind.Meta) {
                        dl.text
                    } else {
                        "$oldTxt $newTxt ${dl.prefix}${dl.text}"
                    }
                    Text(
                        text = lineText,
                        color = fg,
                        fontFamily = f.mono,
                        style = MaterialTheme.typography.bodySmall,
                        maxLines = 1,
                        softWrap = false,
                        modifier = Modifier
                            .background(bg)
                            .padding(horizontal = 8.dp, vertical = 2.dp),
                    )
                }
            }
        }
    }
}

// =============================================================================
// Host-Wired PTY Panel (fail-closed EN/PL/DE)
// =============================================================================

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun CodePtyPanelCard(
    controller: BrulionMobileController,
    state: MobileUiState,
) {
    val p = LocalBrulionPalette.current
    val f = LocalBrulionFonts.current
    val loc = state.locale
    val (stateLabelKey, badgeBg, badgeFg) = when (state.ptyState) {
        PtySessionState.Open -> Triple("pty.state_open", p.greenTint, p.green)
        PtySessionState.Unavailable -> Triple("pty.state_unavailable", p.amberTint, p.amber)
        PtySessionState.Error -> Triple("pty.state_error", p.crimsonTint, p.crimsonText)
        PtySessionState.Closed -> Triple("pty.state_closed", p.layer3, p.inkMuted)
    }

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
            .background(p.layer2)
            .padding(14.dp)
            .testTag("code-pty-panel"),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = BrulionMobileI18n.t(loc, "pty.heading"),
                color = p.ink,
                style = MaterialTheme.typography.titleMedium,
                modifier = Modifier.weight(1f).semantics { heading() },
            )
            DomainBadge(BrulionMobileI18n.t(loc, stateLabelKey), badgeBg, badgeFg)
        }

        if (state.ptyError.isNotBlank()) {
            DomainErrorCard(state.ptyError)
        }
        if (state.ptyStatus.isNotBlank()) {
            Text(
                text = state.ptyStatus,
                color = p.inkMuted,
                style = MaterialTheme.typography.labelSmall,
                modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
            )
        }

        FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            CompactActionButton(
                label = BrulionMobileI18n.t(loc, "pty.open"),
                primary = state.ptyState != PtySessionState.Open,
                modifier = Modifier.testTag("pty-open-button"),
            ) { controller.openPtySession() }
            CompactActionButton(
                label = BrulionMobileI18n.t(loc, "pty.read"),
                primary = false,
                modifier = Modifier.testTag("pty-read-button"),
            ) { controller.readCodePty() }
            CompactActionButton(
                label = BrulionMobileI18n.t(loc, "pty.resize"),
                primary = false,
                modifier = Modifier.testTag("pty-resize-button"),
            ) { controller.resizePtySession(100, 30) }
            CompactActionButton(
                label = BrulionMobileI18n.t(loc, "pty.close"),
                primary = false,
                modifier = Modifier.testTag("pty-close-button"),
            ) { controller.closePtySession() }
        }

        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            DomainTextField(
                value = state.ptyCommandInput,
                onValueChange = controller::updatePtyCommandInput,
                placeholder = BrulionMobileI18n.t(loc, "pty.input_placeholder"),
                accessibilityLabel = BrulionMobileI18n.t(loc, "pty.input_placeholder"),
                modifier = Modifier.weight(1f).testTag("pty-command-input"),
            )
            CompactActionButton(
                label = BrulionMobileI18n.t(loc, "pty.send"),
                primary = false,
                modifier = Modifier.testTag("pty-send-button"),
            ) {
                val cmd = state.ptyCommandInput
                if (cmd.isNotEmpty()) {
                    controller.sendPtyInput(if (cmd.endsWith("\n")) cmd else "$cmd\n")
                }
            }
        }

        Column(
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusSm))
                .background(p.ground)
                .border(1.dp, p.borderSubtle, RoundedCornerShape(BrulionMobileMetrics.RadiusSm))
                .padding(10.dp),
            verticalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            if (state.ptyLines.isEmpty()) {
                Text(
                    text = BrulionMobileI18n.t(loc, "pty.empty_output"),
                    color = p.inkFaint,
                    style = MaterialTheme.typography.bodySmall,
                )
            } else {
                state.ptyLines.takeLast(50).forEach { line ->
                    Text(
                        text = line.formattedLine,
                        color = p.ink,
                        fontFamily = f.mono,
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
            }
        }
    }
}
