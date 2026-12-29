package io.github.januszbit.brulion.mobile

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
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
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

/**
 * Modular interactive Compose views for the additional canonical Phase N3 destinations:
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

        item {
            Column(
                modifier = Modifier.fillMaxWidth(),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                when (destination) {
                    MobileDestination.Habits -> HabitsDomainContent(controller = controller, state = state)
                    MobileDestination.Flashcards -> FlashcardsDomainContent(controller = controller, state = state)
                    MobileDestination.Gym -> GymDomainContent(controller = controller, state = state)
                    MobileDestination.Canvas -> {
                        ActionCard(
                            title = BrulionMobileI18n.t(loc, "dest.canvas_title"),
                            description = BrulionMobileI18n.t(loc, "dest.canvas_desc"),
                            actionLabel = BrulionMobileI18n.t(loc, "aux.drawing_board"),
                            onAction = { controller.openAuxiliaryView(MobileAuxiliaryView.DrawingBoard) },
                        )
                        CanvasDomainContent(controller = controller, state = state)
                    }
                    MobileDestination.Bases -> BasesDomainContent(controller = controller, state = state)
                    MobileDestination.Attachments -> AttachmentsDomainContent(controller = controller, state = state)
                    MobileDestination.Projects -> {
                        ActionCard(
                            title = BrulionMobileI18n.t(loc, "dest.projects_title"),
                            description = BrulionMobileI18n.t(loc, "dest.projects_desc"),
                            actionLabel = BrulionMobileI18n.t(loc, "dest.projects_action"),
                            onAction = { controller.runHostCommand("code_pty_spawn", "{}") },
                        )
                        ProjectsDomainContent(controller = controller, state = state)
                    }
                    MobileDestination.Extensions -> ExtensionsDomainContent(controller = controller, state = state)
                    MobileDestination.Extension -> ExtensionDetailContent(controller = controller, state = state)
                    MobileDestination.Pdf -> {
                        DomainInputCard(
                            label = BrulionMobileI18n.t(loc, "dest.pdf_path_label"),
                            value = state.pdfViewerPath,
                            onValueChange = controller::updatePdfViewerPath,
                            buttonLabel = BrulionMobileI18n.t(loc, "dest.pdf_inspect"),
                            onSubmit = { controller.refreshDestinationData(MobileDestination.Pdf) },
                        )
                        PdfDomainContent(state = state, controller = controller)
                        ActionCard(
                            title = BrulionMobileI18n.t(loc, "dest.pdf_render_title"),
                            description = BrulionMobileI18n.t(loc, "dest.pdf_render_desc"),
                            actionLabel = BrulionMobileI18n.t(loc, "dest.pdf_render_action"),
                            onAction = { controller.renderPdfPage() },
                        )
                    }
                    MobileDestination.WebViewer -> {
                        DomainInputCard(
                            label = BrulionMobileI18n.t(loc, "dest.web_url_label"),
                            value = state.webViewerUrl,
                            onValueChange = controller::updateWebViewerUrl,
                            buttonLabel = BrulionMobileI18n.t(loc, "dest.web_check"),
                            onSubmit = { controller.checkWebViewerUrl() },
                        )
                        DomainEmptyCard(BrulionMobileI18n.t(loc, "dest.web_ready"))
                    }
                    else -> DomainEmptyCard(BrulionMobileI18n.t(loc, "common.no_data"))
                }
            }
        }
    }
}

/** Interactive FIFO Agent Prompt Queue card rendered inside the `agents` destination (zero raw JSON). */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun AgentStreamQueueCard(
    controller: BrulionMobileController,
    state: MobileUiState,
) {
    val p = LocalBrulionPalette.current
    val loc = state.locale
    val stream = state.agentThreadStream

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
            .background(p.layer2)
            .padding(14.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = "${BrulionMobileI18n.t(loc, "agents.queue_title")} (${state.agentThreadId})",
                color = p.ink,
                style = MaterialTheme.typography.titleMedium,
                modifier = Modifier.weight(1f),
            )
            if (stream != null) {
                val (phaseKey, bg, fg) = when (stream.phase) {
                    AgentTurnPhaseView.Idle -> Triple("agents.phase_idle", p.layer3, p.inkMuted)
                    AgentTurnPhaseView.Starting -> Triple("agents.phase_starting", p.violetTint, p.violet)
                    AgentTurnPhaseView.Streaming -> Triple("agents.phase_streaming", p.violetTint, p.violet)
                    AgentTurnPhaseView.AwaitingPermission -> Triple("agents.phase_permission", p.amberTint, p.amber)
                    AgentTurnPhaseView.Canceling -> Triple("agents.phase_canceling", p.amberTint, p.amber)
                    AgentTurnPhaseView.Errored -> Triple("agents.phase_errored", p.crimsonTint, p.crimsonText)
                }
                DomainBadge(BrulionMobileI18n.t(loc, phaseKey), bg, fg)
            }
        }

        val promptLabel = BrulionMobileI18n.t(loc, "a11y.agent_prompt_field")
        DomainTextField(
            value = state.agentPromptInput,
            onValueChange = controller::updateAgentPromptInput,
            placeholder = BrulionMobileI18n.t(loc, "agents.prompt_placeholder"),
            accessibilityLabel = promptLabel,
            modifier = Modifier
                .fillMaxWidth()
                .testTag("agent-prompt-input"),
        )

        FlowRow(
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            CompactActionButton(
                label = BrulionMobileI18n.t(loc, "agents.start_queue"),
                primary = true,
                modifier = Modifier.testTag("agent-queue-start"),
            ) {
                controller.startOrQueueAgentPrompt()
            }
            CompactActionButton(
                label = BrulionMobileI18n.t(loc, "agents.finish_turn"),
                primary = false,
                modifier = Modifier.testTag("agent-queue-finish"),
            ) {
                controller.finishAgentTurn()
            }
            CompactActionButton(
                label = BrulionMobileI18n.t(loc, "agents.cancel_turn"),
                primary = false,
                modifier = Modifier.testTag("agent-queue-cancel"),
            ) {
                controller.cancelAgentTurn()
            }
        }

        if (stream != null) {
            if (stream.lastError.isNotBlank()) {
                DomainErrorCard(stream.lastError)
            }
            if (stream.activePrompt.isNotBlank()) {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusSm))
                        .background(p.layer3)
                        .padding(10.dp),
                    verticalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    Text(BrulionMobileI18n.t(loc, "agents.active_prompt"), color = p.inkMuted, style = MaterialTheme.typography.labelSmall)
                    Text(stream.activePrompt, color = p.ink, style = MaterialTheme.typography.bodyMedium)
                }
            }
            if (stream.streamedText.isNotBlank()) {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusSm))
                        .background(p.layer3)
                        .padding(10.dp),
                    verticalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    Text(BrulionMobileI18n.t(loc, "agents.streamed_response"), color = p.inkMuted, style = MaterialTheme.typography.labelSmall)
                    Text(stream.streamedText, color = p.ink, style = MaterialTheme.typography.bodyMedium)
                }
            }
            if (stream.pendingPermissionSummary.isNotBlank()) {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusSm))
                        .background(p.amberTint)
                        .padding(10.dp),
                    verticalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    Text(BrulionMobileI18n.t(loc, "agents.permission_pending"), color = p.amber, style = MaterialTheme.typography.labelSmall)
                    Text(stream.pendingPermissionSummary, color = p.ink, style = MaterialTheme.typography.bodyMedium)
                }
            }
            if (stream.queue.isNotEmpty()) {
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text(
                        "${BrulionMobileI18n.t(loc, "agents.queued_prompts")} (${stream.queue.size})",
                        color = p.inkMuted,
                        style = MaterialTheme.typography.labelSmall,
                    )
                    stream.queue.forEachIndexed { idx, item ->
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusSm))
                                .background(p.layer3)
                                .padding(horizontal = 10.dp, vertical = 8.dp),
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Text("#${idx + 1}", color = p.violet, style = MaterialTheme.typography.labelSmall)
                            Text(item.text, color = p.ink, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.weight(1f))
                        }
                    }
                }
            }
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
            Box(
                modifier = Modifier
                    .defaultMinSize(minWidth = BrulionMobileMetrics.MinTouchTarget, minHeight = BrulionMobileMetrics.MinTouchTarget)
                    .clickable(role = Role.Button, onClick = onDismiss),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    text = BrulionMobileI18n.t(locale, "common.dismiss"),
                    color = fg,
                    style = MaterialTheme.typography.labelSmall,
                    modifier = Modifier.padding(horizontal = 6.dp),
                )
            }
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
    modifier: Modifier = Modifier,
    onClick: () -> Unit,
) {
    val p = LocalBrulionPalette.current
    Surface(
        shape = RoundedCornerShape(BrulionMobileMetrics.RadiusSm),
        color = if (primary) p.coral else p.layer3,
        modifier = modifier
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
