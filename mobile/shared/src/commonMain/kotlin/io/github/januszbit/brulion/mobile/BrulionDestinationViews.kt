package io.github.januszbit.brulion.mobile

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

/**
 * Modular Compose views for the additional canonical Phase N3 destinations:
 * `habits`, `gym`, `flashcards`, `canvas`, `bases`, `attachments`, `projects`,
 * `extensions`, `extension`, `pdf`, and `webViewer`.
 */
@Composable
internal fun CanonicalDomainDestinationView(
    destination: MobileDestination,
    controller: BrulionMobileController,
    state: MobileUiState,
    bottomInsetPadding: Dp,
) {
    val p = LocalBrulionPalette.current
    val loc = state.locale
    val payloadKey = when (destination) {
        MobileDestination.Habits -> "habits"
        MobileDestination.Flashcards -> "flashcards"
        MobileDestination.Gym -> "gym"
        MobileDestination.Canvas -> "canvas"
        MobileDestination.Bases -> "bases"
        MobileDestination.Attachments -> "attachments"
        MobileDestination.Projects -> "projects"
        MobileDestination.Extensions -> "extensions"
        MobileDestination.Extension -> "extension"
        MobileDestination.Pdf -> "pdf"
        MobileDestination.WebViewer -> "webViewer"
        else -> destination.id
    }
    val payload = state.domainPayloads[payloadKey] ?: "[]"

    val manifestTag = when (destination) {
        MobileDestination.Flashcards -> "flashcards-view"
        MobileDestination.Habits -> "habits-view"
        MobileDestination.Gym -> "gym-view"
        MobileDestination.Canvas -> "canvas-view"
        MobileDestination.Bases -> "bases-view"
        MobileDestination.Attachments -> "attachments-view"
        MobileDestination.Projects -> "projects-view"
        MobileDestination.Extensions -> "extensions-view"
        MobileDestination.Extension -> "extension-host-view"
        MobileDestination.Pdf -> "pdf-view"
        MobileDestination.WebViewer -> "web-viewer-view"
        else -> "${destination.id}-view"
    }

    LazyColumn(
        modifier = Modifier
            .fillMaxSize()
            .background(p.ground)
            .testTag("dest-${destination.id}")
            .semantics { contentDescription = BrulionMobileI18n.destinationLabel(loc, destination) },
        contentPadding = PaddingValues(start = 18.dp, end = 18.dp, top = 16.dp, bottom = bottomInsetPadding),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        item {
            Box(modifier = Modifier.testTag(manifestTag)) {
                DomainHeaderCard(
                    title = BrulionMobileI18n.destinationLabel(loc, destination),
                    subtitle = BrulionMobileI18n.t(loc, "dest.refresh_subtitle"),
                    badgeText = if (destination == MobileDestination.Extension) state.activeExtensionId else BrulionMobileI18n.destinationLabel(loc, destination),
                    refreshLabel = BrulionMobileI18n.t(loc, "common.refresh"),
                    onRefresh = { controller.refreshDestinationData(destination) },
                )
            }
        }

        state.hostStatusBanner?.let { banner ->
            if (banner.kind != HostStatusKind.Ok) {
                item {
                    HostStatusBannerCard(
                        banner = banner,
                        locale = loc,
                        onDismiss = controller::dismissHostStatusBanner,
                    )
                }
            }
        }

        when (destination) {
            MobileDestination.Extensions -> {
                item {
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        listOf("nawyki", "silownia", "fiszki", "asystent").forEach { extId ->
                            Surface(
                                shape = CircleShape,
                                color = if (state.activeExtensionId == extId) p.coral else p.layer3,
                                modifier = Modifier
                                    .defaultMinSize(minHeight = BrulionMobileMetrics.MinTouchTarget)
                                    .semantics {
                                        selected = state.activeExtensionId == extId
                                        role = Role.Button
                                    }
                                    .clickable(role = Role.Button) { controller.selectExtension(extId) },
                            ) {
                                Box(Modifier.padding(horizontal = 12.dp), contentAlignment = Alignment.Center) {
                                    Text(
                                        extId,
                                        color = if (state.activeExtensionId == extId) p.onCoral else p.ink,
                                        style = MaterialTheme.typography.labelMedium,
                                        maxLines = 1,
                                    )
                                }
                            }
                        }
                    }
                }
            }
            MobileDestination.Extension -> {
                item {
                    ActionCard(
                        title = state.activeExtensionId,
                        description = BrulionMobileI18n.t(loc, "dest.extension_desc"),
                        actionLabel = BrulionMobileI18n.t(loc, "dest.extension_action"),
                        onAction = { controller.runHostCommand("code_pty_spawn", "{}") },
                    )
                }
            }
            MobileDestination.Canvas -> {
                item {
                    ActionCard(
                        title = BrulionMobileI18n.t(loc, "dest.canvas_title"),
                        description = BrulionMobileI18n.t(loc, "dest.canvas_desc"),
                        actionLabel = BrulionMobileI18n.t(loc, "aux.drawing_board"),
                        onAction = { controller.openAuxiliaryView(MobileAuxiliaryView.DrawingBoard) },
                    )
                }
            }
            MobileDestination.Pdf -> {
                item {
                    DomainInputCard(
                        label = BrulionMobileI18n.t(loc, "dest.pdf_path_label"),
                        value = state.pdfViewerPath,
                        onValueChange = controller::updatePdfViewerPath,
                        buttonLabel = BrulionMobileI18n.t(loc, "dest.pdf_inspect"),
                        onSubmit = { controller.refreshDestinationData(MobileDestination.Pdf) },
                    )
                }
                item {
                    ActionCard(
                        title = BrulionMobileI18n.t(loc, "dest.pdf_render_title"),
                        description = BrulionMobileI18n.t(loc, "dest.pdf_render_desc"),
                        actionLabel = BrulionMobileI18n.t(loc, "dest.pdf_render_action"),
                        onAction = { controller.renderPdfPage() },
                    )
                }
            }
            MobileDestination.WebViewer -> {
                item {
                    DomainInputCard(
                        label = BrulionMobileI18n.t(loc, "dest.web_url_label"),
                        value = state.webViewerUrl,
                        onValueChange = controller::updateWebViewerUrl,
                        buttonLabel = BrulionMobileI18n.t(loc, "dest.web_check"),
                        onSubmit = { controller.checkWebViewerUrl() },
                    )
                }
            }
            MobileDestination.Projects -> {
                item {
                    ActionCard(
                        title = BrulionMobileI18n.t(loc, "dest.projects_title"),
                        description = BrulionMobileI18n.t(loc, "dest.projects_desc"),
                        actionLabel = BrulionMobileI18n.t(loc, "dest.projects_action"),
                        onAction = { controller.runHostCommand("code_pty_spawn", "{}") },
                    )
                }
            }
            else -> {}
        }

        item {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
                    .background(p.layer2)
                    .padding(14.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Text(BrulionMobileI18n.t(loc, "dest.live_data"), color = p.inkMuted, style = MaterialTheme.typography.labelMedium)
                val displayText = if (destination == MobileDestination.WebViewer) {
                    BrulionMobileI18n.t(loc, "dest.web_ready")
                } else {
                    payload.ifBlank { "[]" }.take(1200)
                }
                Text(
                    text = displayText,
                    color = p.ink,
                    style = MaterialTheme.typography.labelSmall,
                )
            }
        }
    }
}

/** Interactive FIFO Agent Prompt Queue card rendered inside the `agents` destination. */
@Composable
internal fun AgentStreamQueueCard(
    controller: BrulionMobileController,
    state: MobileUiState,
) {
    val p = LocalBrulionPalette.current
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
            .background(p.layer2)
            .padding(14.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text("FIFO agent queue (${state.agentThreadId})", color = p.ink, style = MaterialTheme.typography.titleMedium)
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .defaultMinSize(minHeight = BrulionMobileMetrics.MinTouchTarget)
                .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusSm))
                .background(p.layer3)
                .padding(horizontal = 12.dp, vertical = 10.dp),
            contentAlignment = Alignment.CenterStart,
        ) {
            val promptLabel = BrulionMobileI18n.t(state.locale, "a11y.agent_prompt_field")
            BasicTextField(
                value = state.agentPromptInput,
                onValueChange = controller::updateAgentPromptInput,
                textStyle = MaterialTheme.typography.bodyMedium.copy(color = p.ink),
                cursorBrush = SolidColor(p.coral),
                singleLine = true,
                modifier = Modifier
                    .fillMaxWidth()
                    .testTag("agent-prompt-input")
                    .semantics { contentDescription = promptLabel },
                decorationBox = { inner ->
                    if (state.agentPromptInput.isEmpty()) {
                        Text("Queue prompt…", color = p.inkFaint, style = MaterialTheme.typography.bodyMedium)
                    }
                    inner()
                },
            )
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            CompactActionButton(label = "Start / queue", primary = true) {
                controller.startOrQueueAgentPrompt()
            }
            CompactActionButton(label = "Finish turn", primary = false) {
                controller.finishAgentTurn()
            }
        }
        if (state.agentThreadSnapshotJson != "{}") {
            Text(
                text = state.agentThreadSnapshotJson.take(400),
                color = p.inkMuted,
                style = MaterialTheme.typography.labelSmall,
            )
        }
    }
}

@Composable
internal fun HostStatusBannerCard(
    banner: HostStatusBanner,
    locale: MobileLocale,
    onDismiss: () -> Unit,
) {
    val p = LocalBrulionPalette.current
    val (bg, fg) = when (banner.kind) {
        HostStatusKind.Ok -> p.greenTint to p.green
        HostStatusKind.DelegateRustFfi -> p.violetTint to p.violet
        HostStatusKind.HostTlsRequired, HostStatusKind.HostRuntimeRequired -> p.amberTint to p.amber
        HostStatusKind.Error -> p.crimsonTint to p.crimsonText
    }
    val regionMode = if (banner.kind == HostStatusKind.Error) LiveRegionMode.Assertive else LiveRegionMode.Polite
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
            .background(bg)
            .padding(12.dp)
            .testTag("host-status-banner")
            .semantics { liveRegion = regionMode },
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = BrulionMobileI18n.hostStatusHeading(locale, banner.kind),
                color = fg,
                style = MaterialTheme.typography.labelMedium,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
            Text(
                text = BrulionMobileI18n.t(locale, "common.dismiss"),
                color = fg,
                style = MaterialTheme.typography.labelSmall,
                modifier = Modifier
                    .clickable(role = Role.Button, onClick = onDismiss)
                    .padding(horizontal = 6.dp, vertical = 2.dp),
            )
        }
        Text(text = banner.message, color = p.ink, style = MaterialTheme.typography.bodyMedium)
    }
}

@Composable
private fun DomainHeaderCard(
    title: String,
    subtitle: String,
    badgeText: String,
    refreshLabel: String,
    onRefresh: () -> Unit,
) {
    val p = LocalBrulionPalette.current
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
            .background(p.layer2)
            .padding(14.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                title,
                color = p.ink,
                style = MaterialTheme.typography.headlineSmall,
                modifier = Modifier
                    .weight(1f)
                    .semantics { heading() },
            )
            Surface(shape = CircleShape, color = p.violetTint) {
                Text(
                    badgeText,
                    color = p.violet,
                    style = MaterialTheme.typography.labelSmall,
                    maxLines = 1,
                    modifier = Modifier.padding(horizontal = 8.dp, vertical = 3.dp),
                )
            }
        }
        Text(subtitle, color = p.inkMuted, style = MaterialTheme.typography.labelSmall)
        CompactActionButton(label = refreshLabel, primary = false, onClick = onRefresh)
    }
}

@Composable
private fun ActionCard(
    title: String,
    description: String,
    actionLabel: String,
    onAction: () -> Unit,
) {
    val p = LocalBrulionPalette.current
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
            .background(p.layer2)
            .padding(14.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(title, color = p.ink, style = MaterialTheme.typography.titleMedium)
        Text(description, color = p.inkMuted, style = MaterialTheme.typography.bodyMedium)
        CompactActionButton(label = actionLabel, primary = true, onClick = onAction)
    }
}

@Composable
private fun DomainInputCard(
    label: String,
    value: String,
    onValueChange: (String) -> Unit,
    buttonLabel: String,
    onSubmit: () -> Unit,
) {
    val p = LocalBrulionPalette.current
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
            .background(p.layer2)
            .padding(14.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(label, color = p.inkMuted, style = MaterialTheme.typography.labelMedium)
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .defaultMinSize(minHeight = BrulionMobileMetrics.MinTouchTarget)
                .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusSm))
                .background(p.layer3)
                .padding(horizontal = 12.dp, vertical = 10.dp),
            contentAlignment = Alignment.CenterStart,
        ) {
            BasicTextField(
                value = value,
                onValueChange = onValueChange,
                textStyle = MaterialTheme.typography.bodyMedium.copy(color = p.ink),
                cursorBrush = SolidColor(p.coral),
                singleLine = true,
                modifier = Modifier
                    .fillMaxWidth()
                    .semantics { contentDescription = label },
            )
        }
        CompactActionButton(label = buttonLabel, primary = true, onClick = onSubmit)
    }
}

@Composable
internal fun CompactActionButton(
    label: String,
    primary: Boolean,
    onClick: () -> Unit,
) {
    val p = LocalBrulionPalette.current
    Surface(
        shape = RoundedCornerShape(BrulionMobileMetrics.RadiusSm),
        color = if (primary) p.coral else p.layer3,
        modifier = Modifier
            .defaultMinSize(minHeight = BrulionMobileMetrics.MinTouchTarget)
            .clickable(role = Role.Button, onClick = onClick),
    ) {
        Box(Modifier.padding(horizontal = 14.dp), contentAlignment = Alignment.Center) {
            Text(
                text = label,
                color = if (primary) p.onCoral else p.ink,
                style = MaterialTheme.typography.labelMedium,
                maxLines = 1,
                softWrap = false,
            )
        }
    }
}
