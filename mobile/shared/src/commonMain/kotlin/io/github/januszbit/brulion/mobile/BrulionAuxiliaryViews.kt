package io.github.januszbit.brulion.mobile

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectDragGestures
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
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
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

@Composable
private fun DrawingBoardBody(
    controller: BrulionMobileController,
    state: MobileUiState,
) {
    val p = LocalBrulionPalette.current
    val loc = state.locale
    val activePoints = remember { mutableStateListOf<DrawingPoint>() }
    val activeColor = if (state.darkTheme) 0xFFFF7A66L else 0xFFB8461CL

    Column(
        modifier = Modifier.fillMaxSize(),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            DrawingStrokeTool.entries.forEach { tool ->
                val selected = state.drawingTool == tool
                val lbl = BrulionMobileI18n.t(loc, "draw.${tool.id}")
                Surface(
                    shape = CircleShape,
                    color = if (selected) p.coral else p.layer3,
                    modifier = Modifier
                        .defaultMinSize(minHeight = BrulionMobileMetrics.MinTouchTarget)
                        .semantics {
                            this.selected = selected
                            role = Role.Tab
                        }
                        .clickable(role = Role.Tab) { controller.selectDrawingTool(tool) },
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

        val canvasLabel = "${BrulionMobileI18n.t(loc, "a11y.drawing_canvas")} (${state.drawingStrokes.size})"
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .weight(1f)
                .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
                .background(p.ground)
                .border(1.dp, p.borderStrong, RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
                .testTag("drawing-board-canvas")
                .semantics { contentDescription = canvasLabel }
                .pointerInput(state.drawingTool, activeColor) {
                    detectDragGestures(
                        onDragStart = { offset ->
                            activePoints.clear()
                            activePoints.add(DrawingPoint(offset.x, offset.y))
                        },
                        onDrag = { change, _ ->
                            change.consume()
                            activePoints.add(DrawingPoint(change.position.x, change.position.y))
                        },
                        onDragEnd = {
                            if (activePoints.isNotEmpty()) {
                                controller.addDrawingStroke(activePoints.toList(), colorArgb = activeColor)
                                activePoints.clear()
                            }
                        },
                        onDragCancel = { activePoints.clear() },
                    )
                },
        ) {
            Canvas(modifier = Modifier.fillMaxSize()) {
                val drawStrokePath: (List<DrawingPoint>, Color, Float, Float) -> Unit = { pts, color, width, alpha ->
                    if (pts.size == 1) {
                        drawCircle(
                            color = color.copy(alpha = alpha),
                            radius = width / 2f,
                            center = androidx.compose.ui.geometry.Offset(pts[0].x, pts[0].y),
                        )
                    } else if (pts.size > 1) {
                        val path = Path().apply {
                            moveTo(pts[0].x, pts[0].y)
                            for (i in 1 until pts.size) {
                                lineTo(pts[i].x, pts[i].y)
                            }
                        }
                        drawPath(
                            path = path,
                            color = color.copy(alpha = alpha),
                            style = Stroke(width = width, cap = StrokeCap.Round, join = StrokeJoin.Round),
                        )
                    }
                }

                state.drawingStrokes.forEach { s ->
                    val alpha = if (s.tool == DrawingStrokeTool.Highlighter) 0.4f else 1f
                    val col = if (s.tool == DrawingStrokeTool.Eraser) p.ground else Color(s.colorArgb)
                    drawStrokePath(s.points, col, s.tool.strokeWidthPx, alpha)
                }

                if (activePoints.isNotEmpty()) {
                    val alpha = if (state.drawingTool == DrawingStrokeTool.Highlighter) 0.4f else 1f
                    val col = if (state.drawingTool == DrawingStrokeTool.Eraser) p.ground else Color(activeColor)
                    drawStrokePath(activePoints, col, state.drawingTool.strokeWidthPx, alpha)
                }
            }
        }

        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                CompactActionButton(label = BrulionMobileI18n.t(loc, "draw.undo"), primary = false) {
                    controller.undoDrawingStroke()
                }
                CompactActionButton(label = BrulionMobileI18n.t(loc, "draw.clear"), primary = false) {
                    controller.clearDrawingStrokes()
                }
            }
            CompactActionButton(label = BrulionMobileI18n.t(loc, "draw.save"), primary = true) {
                controller.saveDrawingToVault()
            }
        }
        if (state.drawingSavedNotice.isNotEmpty()) {
            Text(
                state.drawingSavedNotice,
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
