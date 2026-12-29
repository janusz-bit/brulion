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
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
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
import androidx.compose.ui.unit.dp

/**
 * All 6 canonical auxiliary views/dialogs:
 * `StartView`, `IntroView`, `DrawingBoard` (Compose Canvas strokes), `ScanView`,
 * `BackupsView`, and `LogsView`.
 */
@Composable
internal fun AuxiliaryViewOverlay(
    view: MobileAuxiliaryView,
    controller: BrulionMobileController,
    state: MobileUiState,
    onPickDocument: (() -> Unit)? = null,
) {
    val p = LocalBrulionPalette.current
    val loc = state.locale

    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(p.scrimModal)
            .testTag("aux-${view.id}"),
        contentAlignment = Alignment.Center,
    ) {
        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(16.dp)
                .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusLg))
                .background(p.layer1)
                .border(1.dp, p.borderStrong, RoundedCornerShape(BrulionMobileMetrics.RadiusLg))
                .padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = BrulionMobileI18n.auxiliaryViewLabel(loc, view),
                    color = p.ink,
                    style = MaterialTheme.typography.headlineSmall,
                    modifier = Modifier.semantics { heading() },
                )
                IconButton(
                    onClick = controller::closeAuxiliaryView,
                    modifier = Modifier.defaultMinSize(
                        minWidth = BrulionMobileMetrics.MinTouchTarget,
                        minHeight = BrulionMobileMetrics.MinTouchTarget,
                    ),
                ) {
                    Icon(
                        imageVector = Icons.Outlined.Close,
                        contentDescription = BrulionMobileI18n.t(loc, "unsaved.cancel"),
                        tint = p.inkMuted,
                    )
                }
            }

            when (view) {
                MobileAuxiliaryView.StartView -> StartViewBody(controller, state)
                MobileAuxiliaryView.IntroView -> IntroViewBody(controller, state)
                MobileAuxiliaryView.DrawingBoard -> DrawingBoardBody(controller, state)
                MobileAuxiliaryView.ScanView -> ScanViewBody(controller, state, onPickDocument)
                MobileAuxiliaryView.BackupsView -> BackupsViewBody(controller, state)
                MobileAuxiliaryView.LogsView -> LogsViewBody(controller, state)
            }
        }
    }
}

@Composable
private fun StartViewBody(
    controller: BrulionMobileController,
    state: MobileUiState,
) {
    val p = LocalBrulionPalette.current
    val loc = state.locale
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .verticalScroll(rememberScrollState()),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text(
            "${state.vaultName} · ${BrulionMobileI18n.tp(loc, "pages", state.pages.size)}",
            color = p.ink,
            style = MaterialTheme.typography.titleMedium,
        )
        Text(
            BrulionMobileI18n.t(loc, "status.local_ready"),
            color = p.inkMuted,
            style = MaterialTheme.typography.bodyMedium,
        )
        CryptoTcbCompactPill(locale = loc, report = state.cryptoTcb)
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            CompactActionButton(label = BrulionMobileI18n.t(loc, "nav.journal"), primary = true) {
                controller.navigate(MobileDestination.Journal)
            }
            CompactActionButton(label = BrulionMobileI18n.t(loc, "drawer.new_page"), primary = false) {
                controller.closeAuxiliaryView()
                controller.createNewPage()
            }
        }
    }
}

@Composable
private fun IntroViewBody(
    controller: BrulionMobileController,
    state: MobileUiState,
) {
    val p = LocalBrulionPalette.current
    val loc = state.locale
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .verticalScroll(rememberScrollState()),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        listOf(
            "Offline-first Markdown" to "Notes live in pure Blood (229 RPCs, 272 host commands) with instant local search.",
            "Audited E2EE boundary" to "All 12 encryption.* and lock.* calls route fail-closed to Rust ChaCha20-Poly1305 & Argon2id.",
            "Nocny 2 & Papier 2" to "True-black OLED dark surface and warm light paper surface, WCAG AA verified.",
        ).forEach { (heading, body) ->
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
                    .background(p.layer2)
                    .padding(14.dp),
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Text(heading, color = p.ink, style = MaterialTheme.typography.titleMedium)
                Text(body, color = p.inkMuted, style = MaterialTheme.typography.bodyMedium)
            }
        }
        CompactActionButton(label = BrulionMobileI18n.t(loc, "nav.journal"), primary = true) {
            controller.closeAuxiliaryView()
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun DrawingBoardBody(
    controller: BrulionMobileController,
    state: MobileUiState,
) {
    val p = LocalBrulionPalette.current
    val loc = state.locale
    val doc = state.vectorDrawingDoc
    val swatches = if (state.darkTheme) BrulionDrawingPalette.Nocny2Swatches else BrulionDrawingPalette.Papier2Swatches
    val activePoints = remember { mutableStateListOf<DrawingPoint>() }
    var dragStart by remember { mutableStateOf<Offset?>(null) }
    var dragCurrent by remember { mutableStateOf<Offset?>(null) }

    Column(
        modifier = Modifier.fillMaxSize(),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        // Vector tool selector (wrapping FlowRow prevents clipping at 360dp)
        FlowRow(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            VectorDrawingTool.entries.forEach { tool ->
                val selected = doc.activeTool == tool
                val lbl = BrulionMobileI18n.t(loc, "draw.${tool.id}")
                Surface(
                    shape = CircleShape,
                    color = if (selected) p.coral else p.layer3,
                    modifier = Modifier
                        .defaultMinSize(minHeight = BrulionMobileMetrics.MinTouchTarget)
                        .testTag("draw-tool-${tool.id}")
                        .semantics {
                            this.selected = selected
                            role = Role.Tab
                        }
                        .clickable(role = Role.Tab) { controller.selectVectorDrawingTool(tool) },
                ) {
                    Box(Modifier.padding(horizontal = 12.dp), contentAlignment = Alignment.Center) {
                        Text(
                            lbl,
                            color = if (selected) p.onCoral else p.ink,
                            style = MaterialTheme.typography.labelMedium,
                            maxLines = 1,
                        )
                    }
                }
            }
        }

        // Nocny 2 / Papier 2 ink swatches (all explicitly labelled for TalkBack)
        val swatchLabel = BrulionMobileI18n.t(loc, "draw.swatches")
        Row(
            modifier = Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            swatches.forEachIndexed { idx, hex ->
                val isSel = doc.strokeColor.equals(hex, ignoreCase = true)
                val col = Color(BrulionDrawingPalette.parseHexColorArgb(hex))
                Box(
                    modifier = Modifier
                        .size(BrulionMobileMetrics.MinTouchTarget)
                        .clip(CircleShape)
                        .border(if (isSel) 2.5.dp else 1.dp, if (isSel) p.coral else p.borderStrong, CircleShape)
                        .padding(6.dp)
                        .clip(CircleShape)
                        .background(col)
                        .testTag("draw-swatch-$idx")
                        .semantics {
                            contentDescription = "$swatchLabel $hex"
                            selected = isSel
                            role = Role.RadioButton
                        }
                        .clickable(role = Role.RadioButton) { controller.setDrawingStrokeColor(hex) },
                )
            }
            DomainBadge(
                text = "${BrulionMobileI18n.t(loc, "draw.elements_count")}: ${doc.elements.size}",
                background = p.layer3,
                foreground = p.inkMuted,
            )
            if (doc.isDirty) {
                DomainBadge(
                    text = BrulionMobileI18n.t(loc, "draw.dirty"),
                    background = p.amberTint,
                    foreground = p.amber,
                )
            }
        }

        if (doc.activeTool == VectorDrawingTool.Text) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                DomainTextField(
                    value = state.drawingTextInput,
                    onValueChange = controller::updateDrawingTextInput,
                    placeholder = BrulionMobileI18n.t(loc, "draw.text_placeholder"),
                    accessibilityLabel = BrulionMobileI18n.t(loc, "draw.text_placeholder"),
                    modifier = Modifier.weight(1f).testTag("draw-text-input"),
                )
                CompactActionButton(
                    label = BrulionMobileI18n.t(loc, "draw.add_text"),
                    primary = true,
                    modifier = Modifier.testTag("draw-add-text-button"),
                ) {
                    controller.addVectorDrawingText(24.0, 24.0 + doc.elements.size * 22.0)
                }
            }
        }

        val totalCount = doc.elements.size + state.drawingStrokes.size
        val canvasLabel = "${BrulionMobileI18n.t(loc, "a11y.drawing_canvas")} ($totalCount)"
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .weight(1f)
                .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
                .background(p.ground)
                .border(1.dp, p.borderStrong, RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
                .testTag("drawing-board-canvas")
                .semantics { contentDescription = canvasLabel }
                .pointerInput(doc.activeTool, state.drawingTextInput) {
                    detectTapGestures { offset ->
                        when (doc.activeTool) {
                            VectorDrawingTool.Select -> controller.selectDrawingElementAt(offset.x.toDouble(), offset.y.toDouble())
                            VectorDrawingTool.Text -> if (state.drawingTextInput.isNotBlank()) {
                                controller.addVectorDrawingText(offset.x.toDouble(), offset.y.toDouble())
                            }
                            else -> Unit
                        }
                    }
                }
                .pointerInput(doc.activeTool, doc.strokeColor, doc.selectedElementId) {
                    detectDragGestures(
                        onDragStart = { offset ->
                            dragStart = offset
                            dragCurrent = offset
                            if (doc.activeTool == VectorDrawingTool.Pen) {
                                activePoints.clear()
                                activePoints.add(DrawingPoint(offset.x, offset.y))
                            }
                        },
                        onDrag = { change, dragAmount ->
                            change.consume()
                            dragCurrent = change.position
                            when (doc.activeTool) {
                                VectorDrawingTool.Pen -> activePoints.add(DrawingPoint(change.position.x, change.position.y))
                                VectorDrawingTool.Select -> controller.moveSelectedDrawingElement(dragAmount.x.toDouble(), dragAmount.y.toDouble())
                                else -> Unit
                            }
                        },
                        onDragEnd = {
                            val start = dragStart
                            val end = dragCurrent
                            when (doc.activeTool) {
                                VectorDrawingTool.Pen -> if (activePoints.isNotEmpty()) {
                                    controller.addVectorDrawingStroke(activePoints.toList())
                                }
                                VectorDrawingTool.Rect -> if (start != null && end != null) {
                                    controller.addVectorDrawingRect(
                                        start.x.toDouble(),
                                        start.y.toDouble(),
                                        (end.x - start.x).toDouble(),
                                        (end.y - start.y).toDouble(),
                                    )
                                }
                                VectorDrawingTool.Ellipse -> if (start != null && end != null) {
                                    controller.addVectorDrawingEllipse(
                                        start.x.toDouble(),
                                        start.y.toDouble(),
                                        (end.x - start.x).toDouble(),
                                        (end.y - start.y).toDouble(),
                                    )
                                }
                                VectorDrawingTool.Arrow -> if (start != null && end != null) {
                                    controller.addVectorDrawingArrow(
                                        start.x.toDouble(),
                                        start.y.toDouble(),
                                        end.x.toDouble(),
                                        end.y.toDouble(),
                                    )
                                }
                                else -> Unit
                            }
                            activePoints.clear()
                            dragStart = null
                            dragCurrent = null
                        },
                        onDragCancel = {
                            activePoints.clear()
                            dragStart = null
                            dragCurrent = null
                        },
                    )
                },
        ) {
            Canvas(modifier = Modifier.fillMaxSize()) {
                val drawPolyline: (List<Offset>, Color, Float) -> Unit = { pts, color, width ->
                    if (pts.size == 1) {
                        drawCircle(color = color, radius = width / 2f, center = pts[0])
                    } else if (pts.size > 1) {
                        val path = Path().apply {
                            moveTo(pts[0].x, pts[0].y)
                            for (i in 1 until pts.size) lineTo(pts[i].x, pts[i].y)
                        }
                        drawPath(
                            path = path,
                            color = color,
                            style = Stroke(width = width, cap = StrokeCap.Round, join = StrokeJoin.Round),
                        )
                    }
                }

                // Legacy strokes compatibility
                state.drawingStrokes.forEach { s ->
                    val alpha = if (s.tool == DrawingStrokeTool.Highlighter) 0.4f else 1f
                    val col = if (s.tool == DrawingStrokeTool.Eraser) p.ground else Color(s.colorArgb).copy(alpha = alpha)
                    drawPolyline(s.points.map { Offset(it.x, it.y) }, col, s.tool.strokeWidthPx)
                }

                // Vector Excalidraw-compatible elements
                doc.elements.forEach { el ->
                    val col = Color(BrulionDrawingPalette.parseHexColorArgb(el.strokeColor)).copy(alpha = el.opacity.coerceIn(0, 100) / 100f)
                    val sw = el.strokeWidth.toFloat().coerceIn(1f, 24f)
                    val isSel = el.id == doc.selectedElementId
                    val hasFill = !el.backgroundColor.equals("transparent", ignoreCase = true)
                    val fillCol = Color(BrulionDrawingPalette.parseHexColorArgb(el.backgroundColor))
                    when (el.kind) {
                        DrawingElementKind.Freedraw -> {
                            val pts = el.points.map { Offset((el.x + it.x).toFloat(), (el.y + it.y).toFloat()) }
                            drawPolyline(pts, col, sw)
                        }
                        DrawingElementKind.Rectangle -> {
                            val tl = Offset(el.x.toFloat(), el.y.toFloat())
                            val sz = Size(el.width.toFloat().coerceAtLeast(4f), el.height.toFloat().coerceAtLeast(4f))
                            if (hasFill) drawRect(color = fillCol, topLeft = tl, size = sz)
                            drawRect(color = col, topLeft = tl, size = sz, style = Stroke(width = sw))
                        }
                        DrawingElementKind.Ellipse -> {
                            val tl = Offset(el.x.toFloat(), el.y.toFloat())
                            val sz = Size(el.width.toFloat().coerceAtLeast(4f), el.height.toFloat().coerceAtLeast(4f))
                            if (hasFill) drawOval(color = fillCol, topLeft = tl, size = sz)
                            drawOval(color = col, topLeft = tl, size = sz, style = Stroke(width = sw))
                        }
                        DrawingElementKind.Diamond -> {
                            val cx = (el.x + el.width / 2.0).toFloat()
                            val cy = (el.y + el.height / 2.0).toFloat()
                            val diamond = Path().apply {
                                moveTo(cx, el.y.toFloat())
                                lineTo((el.x + el.width).toFloat(), cy)
                                lineTo(cx, (el.y + el.height).toFloat())
                                lineTo(el.x.toFloat(), cy)
                                close()
                            }
                            if (hasFill) drawPath(diamond, color = fillCol)
                            drawPath(diamond, color = col, style = Stroke(width = sw))
                        }
                        DrawingElementKind.Line, DrawingElementKind.Arrow -> {
                            val pts = if (el.points.size >= 2) {
                                el.points.map { Offset((el.x + it.x).toFloat(), (el.y + it.y).toFloat()) }
                            } else {
                                listOf(
                                    Offset(el.x.toFloat(), el.y.toFloat()),
                                    Offset((el.x + el.width).toFloat(), (el.y + el.height).toFloat()),
                                )
                            }
                            drawPolyline(pts, col, sw)
                            if (el.kind == DrawingElementKind.Arrow && pts.size >= 2) {
                                val tip = pts.last()
                                val prev = pts[pts.size - 2]
                                val angle = kotlin.math.atan2((tip.y - prev.y).toDouble(), (tip.x - prev.x).toDouble())
                                val headLen = 12.0
                                val p1 = Offset(
                                    (tip.x - headLen * kotlin.math.cos(angle - 0.5)).toFloat(),
                                    (tip.y - headLen * kotlin.math.sin(angle - 0.5)).toFloat(),
                                )
                                val p2 = Offset(
                                    (tip.x - headLen * kotlin.math.cos(angle + 0.5)).toFloat(),
                                    (tip.y - headLen * kotlin.math.sin(angle + 0.5)).toFloat(),
                                )
                                drawLine(col, tip, p1, strokeWidth = sw)
                                drawLine(col, tip, p2, strokeWidth = sw)
                            }
                        }
                        DrawingElementKind.Text -> {
                            drawRect(
                                color = col.copy(alpha = 0.25f),
                                topLeft = Offset(el.x.toFloat(), el.y.toFloat()),
                                size = Size(el.width.toFloat().coerceAtLeast(36f), el.height.toFloat().coerceAtLeast(20f)),
                                style = Stroke(width = 1f),
                            )
                        }
                    }
                    if (isSel) {
                        drawRect(
                            color = p.focusBlue,
                            topLeft = Offset((el.x - 4).toFloat(), (el.y - 4).toFloat()),
                            size = Size((el.width + 8).toFloat().coerceAtLeast(28f), (el.height + 8).toFloat().coerceAtLeast(24f)),
                            style = Stroke(width = 1.5f),
                        )
                    }
                }

                // Live preview while dragging
                val previewCol = Color(BrulionDrawingPalette.parseHexColorArgb(doc.strokeColor))
                val start = dragStart
                val cur = dragCurrent
                if (doc.activeTool == VectorDrawingTool.Pen && activePoints.isNotEmpty()) {
                    drawPolyline(activePoints.map { Offset(it.x, it.y) }, previewCol, doc.strokeWidth.toFloat())
                } else if (start != null && cur != null) {
                    val tl = Offset(minOf(start.x, cur.x), minOf(start.y, cur.y))
                    val sz = Size(kotlin.math.abs(cur.x - start.x).coerceAtLeast(2f), kotlin.math.abs(cur.y - start.y).coerceAtLeast(2f))
                    when (doc.activeTool) {
                        VectorDrawingTool.Rect -> drawRect(previewCol, tl, sz, style = Stroke(width = 2f))
                        VectorDrawingTool.Ellipse -> drawOval(previewCol, tl, sz, style = Stroke(width = 2f))
                        VectorDrawingTool.Arrow -> drawLine(previewCol, start, cur, strokeWidth = 2f)
                        else -> Unit
                    }
                }
            }

            // Accessible text labels for text annotations
            val textElements = doc.elements.filter { it.kind == DrawingElementKind.Text && it.text.isNotBlank() }
            if (textElements.isNotEmpty()) {
                Column(
                    modifier = Modifier.align(Alignment.TopStart).padding(8.dp),
                    verticalArrangement = Arrangement.spacedBy(2.dp),
                ) {
                    textElements.take(6).forEach { el ->
                        Text(
                            text = el.text,
                            color = Color(BrulionDrawingPalette.parseHexColorArgb(el.strokeColor)),
                            style = MaterialTheme.typography.labelMedium,
                        )
                    }
                }
            }
        }

        // Actions row
        FlowRow(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            CompactActionButton(
                label = BrulionMobileI18n.t(loc, "draw.undo"),
                primary = false,
                modifier = Modifier.testTag("draw-undo-button"),
            ) {
                if (doc.canUndo) controller.undoVectorDrawing() else controller.undoDrawingStroke()
            }
            CompactActionButton(
                label = BrulionMobileI18n.t(loc, "draw.redo"),
                primary = false,
                modifier = Modifier.testTag("draw-redo-button"),
            ) { controller.redoVectorDrawing() }
            if (doc.selectedElementId != null) {
                CompactActionButton(
                    label = BrulionMobileI18n.t(loc, "draw.delete_selected"),
                    primary = false,
                    modifier = Modifier.testTag("draw-delete-button"),
                ) { controller.deleteSelectedDrawingElement() }
            }
            CompactActionButton(
                label = BrulionMobileI18n.t(loc, "draw.clear"),
                primary = false,
                modifier = Modifier.testTag("draw-clear-button"),
            ) { controller.clearVectorDrawing() }
            CompactActionButton(
                label = BrulionMobileI18n.t(loc, "draw.export_excalidraw"),
                primary = false,
                modifier = Modifier.testTag("draw-export-button"),
            ) { controller.exportExcalidrawV2() }
            CompactActionButton(
                label = BrulionMobileI18n.t(loc, "draw.save"),
                primary = true,
                modifier = Modifier.testTag("draw-save-button"),
            ) {
                if (doc.elements.isNotEmpty() || state.drawingStrokes.isEmpty()) {
                    controller.saveVectorDrawingToVault()
                } else {
                    controller.saveDrawingToVault()
                }
            }
        }

        if (state.drawingError.isNotEmpty()) {
            DomainErrorCard(state.drawingError)
        }
        val notice = state.drawingSavedNotice.ifBlank { state.drawingExportedNotice }
        if (notice.isNotEmpty()) {
            Text(
                notice,
                color = p.inkMuted,
                style = MaterialTheme.typography.labelSmall,
                modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
            )
        }
    }
}

@Composable
private fun ScanViewBody(
    controller: BrulionMobileController,
    state: MobileUiState,
    onPickDocument: (() -> Unit)? = null,
) {
    val p = LocalBrulionPalette.current
    val loc = state.locale
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .verticalScroll(rememberScrollState()),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text(
            BrulionMobileI18n.t(loc, "scan.notice"),
            color = p.inkMuted,
            style = MaterialTheme.typography.bodyMedium,
        )
        state.hostStatusBanner?.let { banner ->
            HostStatusBannerCard(banner = banner, locale = loc, onDismiss = controller::dismissHostStatusBanner)
        }
        CompactActionButton(label = BrulionMobileI18n.t(loc, "scan.run"), primary = true) {
            if (onPickDocument != null) {
                onPickDocument()
            } else {
                controller.runScanRuntimeCheck()
            }
        }
        if (state.scanStatusMessage.isNotEmpty()) {
            Text(
                state.scanStatusMessage,
                color = p.amber,
                style = MaterialTheme.typography.labelMedium,
                modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
            )
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun BackupsViewBody(
    controller: BrulionMobileController,
    state: MobileUiState,
) {
    val p = LocalBrulionPalette.current
    val loc = state.locale
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .verticalScroll(rememberScrollState()),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        FlowRow(
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            CompactActionButton(
                label = BrulionMobileI18n.t(loc, "backups.create"),
                primary = true,
                modifier = Modifier.testTag("backups-create-button"),
            ) {
                controller.createBackup()
            }
            CompactActionButton(
                label = BrulionMobileI18n.t(loc, "common.refresh"),
                primary = false,
                modifier = Modifier.testTag("backups-refresh-button"),
            ) {
                controller.refreshBackups()
            }
        }
        if (state.backupsError.isNotBlank()) {
            DomainErrorCard(state.backupsError)
        }
        if (state.backups.isEmpty()) {
            DomainEmptyCard(BrulionMobileI18n.t(loc, "backups.empty"))
            return@Column
        }
        state.backups.forEachIndexed { idx, bkp ->
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
                    .background(p.layer2)
                    .padding(14.dp)
                    .testTag("backup-card-$idx"),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        text = bkp.id,
                        color = p.ink,
                        style = MaterialTheme.typography.titleMedium,
                        modifier = Modifier.weight(1f),
                    )
                    DomainBadge(
                        text = BrulionFormatters.byteSize(bkp.totalBytes),
                        background = p.layer3,
                        foreground = p.linkBlue,
                    )
                }
                FlowRow(
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    DomainBadge(
                        text = BrulionMobileI18n.tp(loc, "notes", bkp.noteCount),
                        background = p.greenTint,
                        foreground = p.green,
                    )
                    if (bkp.createdAt.isNotBlank()) {
                        DomainBadge(
                            text = "${BrulionMobileI18n.t(loc, "backups.created")}: ${BrulionFormatters.shortTimestamp(bkp.createdAt)}",
                            background = p.layer3,
                            foreground = p.inkMuted,
                        )
                    }
                }
                if (bkp.manifestChecksum.isNotBlank()) {
                    Text(
                        text = "${BrulionMobileI18n.t(loc, "backups.checksum")}: ${bkp.manifestChecksum.take(12)}",
                        color = p.inkFaint,
                        style = MaterialTheme.typography.labelSmall,
                    )
                }
                CompactActionButton(
                    label = BrulionMobileI18n.t(loc, "backups.restore"),
                    primary = false,
                    modifier = Modifier.testTag("backup-restore-$idx"),
                ) {
                    controller.restoreBackup(bkp.id)
                }
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun LogsViewBody(
    controller: BrulionMobileController,
    state: MobileUiState,
) {
    val p = LocalBrulionPalette.current
    val loc = state.locale
    val filtered = state.diagnosticLogs.filter { it.matches(state.logLevelFilter) }

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .verticalScroll(rememberScrollState()),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        FlowRow(
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            CompactActionButton(
                label = BrulionMobileI18n.t(loc, "logs.refresh"),
                primary = true,
                modifier = Modifier.testTag("logs-refresh-button"),
            ) {
                controller.refreshLogs()
            }
            CompactActionButton(
                label = BrulionMobileI18n.t(loc, "logs.clear"),
                primary = false,
                modifier = Modifier.testTag("logs-clear-button"),
            ) {
                controller.clearLogs()
            }
        }

        Row(
            modifier = Modifier
                .fillMaxWidth()
                .horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            LogLevelFilter.entries.forEach { filter ->
                val isSelected = state.logLevelFilter == filter
                Surface(
                    shape = CircleShape,
                    color = if (isSelected) p.coral else p.layer2,
                    modifier = Modifier
                        .defaultMinSize(minHeight = BrulionMobileMetrics.MinTouchTarget)
                        .testTag("logs-filter-${filter.id}")
                        .semantics {
                            selected = isSelected
                            role = Role.Tab
                        }
                        .clickable(role = Role.Tab) { controller.selectLogLevelFilter(filter) },
                ) {
                    Box(Modifier.padding(horizontal = 12.dp), contentAlignment = Alignment.Center) {
                        Text(
                            text = BrulionMobileI18n.t(loc, "logs.filter_${filter.id}"),
                            color = if (isSelected) p.onCoral else p.inkMuted,
                            style = MaterialTheme.typography.labelMedium,
                            maxLines = 1,
                            softWrap = false,
                        )
                    }
                }
            }
        }

        if (state.logsError.isNotBlank()) {
            DomainErrorCard(state.logsError)
        }

        if (state.diagnosticLogs.isEmpty()) {
            DomainEmptyCard(BrulionMobileI18n.t(loc, "logs.empty"))
            return@Column
        }
        if (filtered.isEmpty()) {
            DomainEmptyCard(BrulionMobileI18n.t(loc, "logs.empty_filtered"))
            return@Column
        }

        filtered.forEachIndexed { idx, entry ->
            val (levelBg, levelFg) = when (entry.levelNormalized) {
                "error" -> p.crimsonTint to p.crimsonText
                "warn" -> p.amberTint to p.amber
                "debug" -> p.layer3 to p.inkMuted
                else -> p.layer3 to p.linkBlue
            }
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
                    .background(p.layer2)
                    .padding(12.dp)
                    .testTag("log-entry-$idx"),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    DomainBadge(entry.levelNormalized.uppercase(), levelBg, levelFg)
                    DomainBadge(entry.source, p.violetTint, p.violet)
                    Text(
                        text = "#${entry.seq}",
                        color = p.inkFaint,
                        style = MaterialTheme.typography.labelSmall,
                    )
                }
                Text(
                    text = entry.message,
                    color = p.ink,
                    style = MaterialTheme.typography.bodyMedium,
                )
            }
        }
    }
}
