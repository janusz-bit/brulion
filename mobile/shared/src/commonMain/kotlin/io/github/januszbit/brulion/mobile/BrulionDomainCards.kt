package io.github.januszbit.brulion.mobile

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

/**
 * Interactive Nocny 2 / Papier 2 Compose cards for the 10 canonical domain destinations
 * replacing raw truncated JSON dumps.
 */

@Composable
internal fun DomainErrorCard(message: String) {
    val p = LocalBrulionPalette.current
    Box(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
            .background(p.crimsonTint)
            .padding(12.dp)
            .semantics { liveRegion = LiveRegionMode.Assertive },
    ) {
        Text(
            text = message,
            color = p.crimsonText,
            style = MaterialTheme.typography.bodyMedium,
        )
    }
}

@Composable
internal fun DomainEmptyCard(message: String) {
    val p = LocalBrulionPalette.current
    Box(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
            .background(p.layer2)
            .padding(16.dp),
    ) {
        Text(
            text = message,
            color = p.inkMuted,
            style = MaterialTheme.typography.bodyMedium,
        )
    }
}

@Composable
internal fun DomainBadge(
    text: String,
    background: Color,
    foreground: Color,
) {
    Surface(shape = CircleShape, color = background) {
        Text(
            text = text,
            color = foreground,
            style = MaterialTheme.typography.labelSmall,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.padding(horizontal = 8.dp, vertical = 3.dp),
        )
    }
}

@Composable
internal fun DomainTextField(
    value: String,
    onValueChange: (String) -> Unit,
    placeholder: String,
    accessibilityLabel: String,
    modifier: Modifier = Modifier,
) {
    val p = LocalBrulionPalette.current
    Box(
        modifier = modifier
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
                .semantics { contentDescription = accessibilityLabel },
            decorationBox = { inner ->
                if (value.isEmpty()) {
                    Text(
                        text = placeholder,
                        color = p.inkFaint,
                        style = MaterialTheme.typography.bodyMedium,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                inner()
            },
        )
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun HabitsDomainContent(
    controller: BrulionMobileController,
    state: MobileUiState,
) {
    val p = LocalBrulionPalette.current
    val loc = state.locale

    state.domainErrors["habits"]?.let { DomainErrorCard(it) }

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
            .background(p.layer2)
            .padding(14.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        DomainTextField(
            value = state.habitNameInput,
            onValueChange = controller::updateHabitNameInput,
            placeholder = BrulionMobileI18n.t(loc, "habits.add_placeholder"),
            accessibilityLabel = BrulionMobileI18n.t(loc, "habits.add_placeholder"),
            modifier = Modifier
                .fillMaxWidth()
                .testTag("habit-add-input"),
        )
        CompactActionButton(
            label = BrulionMobileI18n.t(loc, "habits.add_action"),
            primary = true,
            modifier = Modifier.testTag("habit-add-button"),
        ) {
            controller.createHabit()
        }
    }

    if (state.habits.isEmpty()) {
        DomainEmptyCard(BrulionMobileI18n.t(loc, "habits.empty"))
        return
    }

    state.habits.forEachIndexed { idx, habit ->
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
                .background(p.layer2)
                .padding(14.dp)
                .testTag("habit-card-$idx"),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = habit.name,
                    color = p.ink,
                    style = MaterialTheme.typography.titleMedium,
                    modifier = Modifier.weight(1f),
                )
                DomainBadge(
                    text = habit.schedule,
                    background = p.violetTint,
                    foreground = p.violet,
                )
            }
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                DomainBadge(
                    text = "${BrulionMobileI18n.t(loc, "habits.streak")}: ${habit.currentStreak}",
                    background = p.coralTint,
                    foreground = p.coralText,
                )
                DomainBadge(
                    text = "${BrulionMobileI18n.t(loc, "habits.best")}: ${habit.longestStreak}",
                    background = p.amberTint,
                    foreground = p.amber,
                )
                DomainBadge(
                    text = "${BrulionMobileI18n.t(loc, "habits.total")}: ${habit.totalChecks}",
                    background = p.greenTint,
                    foreground = p.green,
                )
            }
            CompactActionButton(
                label = BrulionMobileI18n.t(loc, "habits.toggle"),
                primary = true,
                modifier = Modifier.testTag("habit-toggle-$idx"),
            ) {
                controller.toggleHabit(habit.name)
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun FlashcardsDomainContent(
    controller: BrulionMobileController,
    state: MobileUiState,
) {
    val p = LocalBrulionPalette.current
    val loc = state.locale

    state.domainErrors["flashcards"]?.let { DomainErrorCard(it) }

    state.flashcardStats?.let { stats ->
        FlowRow(
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
                .background(p.layer2)
                .padding(12.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            DomainBadge("${BrulionMobileI18n.t(loc, "flashcards.stats_due")}: ${stats.dueCount}", p.coralTint, p.coralText)
            DomainBadge("${BrulionMobileI18n.t(loc, "flashcards.stats_new")}: ${stats.newCount}", p.violetTint, p.violet)
            DomainBadge("${BrulionMobileI18n.t(loc, "flashcards.stats_review")}: ${stats.reviewCount}", p.layer3, p.linkBlue)
            DomainBadge("${BrulionMobileI18n.t(loc, "flashcards.stats_total")}: ${stats.total}", p.layer3, p.inkMuted)
            if (stats.avgRetrievability > 0.0) {
                DomainBadge(
                    "${BrulionMobileI18n.t(loc, "flashcards.retention")}: ${BrulionFormatters.percent(stats.avgRetrievability)}",
                    p.greenTint,
                    p.green,
                )
            }
        }
    }

    if (state.flashcardsDue.isEmpty()) {
        DomainEmptyCard(BrulionMobileI18n.t(loc, "flashcards.empty"))
        return
    }

    val card = state.flashcardsDue.first()
    val revealed = card.id in state.revealedFlashcardIds

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
            .background(p.layer2)
            .padding(16.dp)
            .testTag("flashcard-active"),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        FlowRow(
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            if (card.deck.isNotBlank()) {
                DomainBadge(card.deck, p.violetTint, p.violet)
            }
            DomainBadge(card.cardState, p.layer3, p.inkMuted)
            if (card.dueDate.isNotBlank()) {
                DomainBadge(card.dueDate, p.amberTint, p.amber)
            }
        }
        Text(
            text = card.question,
            color = p.ink,
            style = MaterialTheme.typography.titleLarge,
        )
        if (revealed && card.answer.isNotBlank()) {
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusSm))
                    .background(p.layer3)
                    .padding(12.dp),
            ) {
                Text(
                    text = card.answer,
                    color = p.ink,
                    style = MaterialTheme.typography.bodyLarge,
                )
            }
        }
        CompactActionButton(
            label = BrulionMobileI18n.t(loc, if (revealed) "flashcards.hide_answer" else "flashcards.show_answer"),
            primary = !revealed,
            modifier = Modifier.testTag("flashcard-flip-${card.id}"),
        ) {
            controller.flipFlashcard(card.id)
        }
        if (revealed) {
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                GradeButton("Again", BrulionMobileI18n.t(loc, "flashcards.grade_again"), p.crimsonTint, p.crimsonText) {
                    controller.reviewFlashcard(card.id, "Again")
                }
                GradeButton("Hard", BrulionMobileI18n.t(loc, "flashcards.grade_hard"), p.amberTint, p.amber) {
                    controller.reviewFlashcard(card.id, "Hard")
                }
                GradeButton("Good", BrulionMobileI18n.t(loc, "flashcards.grade_good"), p.greenTint, p.green) {
                    controller.reviewFlashcard(card.id, "Good")
                }
                GradeButton("Easy", BrulionMobileI18n.t(loc, "flashcards.grade_easy"), p.layer3, p.linkBlue) {
                    controller.reviewFlashcard(card.id, "Easy")
                }
            }
        }
    }
}

@Composable
private fun GradeButton(
    gradeId: String,
    label: String,
    bg: Color,
    fg: Color,
    onClick: () -> Unit,
) {
    Surface(
        shape = RoundedCornerShape(BrulionMobileMetrics.RadiusSm),
        color = bg,
        modifier = Modifier
            .defaultMinSize(minWidth = 68.dp, minHeight = BrulionMobileMetrics.MinTouchTarget)
            .testTag("flashcard-grade-$gradeId")
            .clickable(role = Role.Button, onClick = onClick),
    ) {
        Box(Modifier.padding(horizontal = 12.dp), contentAlignment = Alignment.Center) {
            Text(label, color = fg, style = MaterialTheme.typography.labelMedium, maxLines = 1, softWrap = false)
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun GymDomainContent(
    controller: BrulionMobileController,
    state: MobileUiState,
) {
    val p = LocalBrulionPalette.current
    val loc = state.locale

    state.domainErrors["gym"]?.let { DomainErrorCard(it) }

    val summary = state.gymSummary
    if (summary != null) {
        FlowRow(
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
                .background(p.layer2)
                .padding(12.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            DomainBadge("${BrulionMobileI18n.t(loc, "gym.sessions")}: ${summary.sessionCount}", p.coralTint, p.coralText)
            DomainBadge("${BrulionMobileI18n.t(loc, "gym.tonnage")}: ${BrulionFormatters.oneDecimal(summary.totalTonnageKg)} kg", p.greenTint, p.green)
            summary.weightTrend.latestKg?.let { latest ->
                DomainBadge("${BrulionMobileI18n.t(loc, "gym.latest_weight")}: ${BrulionFormatters.oneDecimal(latest)} kg", p.layer3, p.linkBlue)
            }
        }
    }

    // Log workout set card
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
            .background(p.layer2)
            .padding(14.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(BrulionMobileI18n.t(loc, "gym.log_set_title"), color = p.ink, style = MaterialTheme.typography.titleMedium)
        DomainTextField(
            value = state.gymExerciseInput,
            onValueChange = controller::updateGymExerciseInput,
            placeholder = BrulionMobileI18n.t(loc, "gym.exercise_placeholder"),
            accessibilityLabel = BrulionMobileI18n.t(loc, "gym.exercise_placeholder"),
            modifier = Modifier.fillMaxWidth().testTag("gym-exercise-input"),
        )
        Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            DomainTextField(
                value = state.gymWeightInput,
                onValueChange = controller::updateGymWeightInput,
                placeholder = BrulionMobileI18n.t(loc, "gym.weight_placeholder"),
                accessibilityLabel = BrulionMobileI18n.t(loc, "gym.weight_placeholder"),
                modifier = Modifier.weight(1f).testTag("gym-weight-input"),
            )
            DomainTextField(
                value = state.gymRepsInput,
                onValueChange = controller::updateGymRepsInput,
                placeholder = BrulionMobileI18n.t(loc, "gym.reps_placeholder"),
                accessibilityLabel = BrulionMobileI18n.t(loc, "gym.reps_placeholder"),
                modifier = Modifier.weight(1f).testTag("gym-reps-input"),
            )
            DomainTextField(
                value = state.gymSetsInput,
                onValueChange = controller::updateGymSetsInput,
                placeholder = BrulionMobileI18n.t(loc, "gym.sets_placeholder"),
                accessibilityLabel = BrulionMobileI18n.t(loc, "gym.sets_placeholder"),
                modifier = Modifier.weight(1f).testTag("gym-sets-input"),
            )
        }
        CompactActionButton(
            label = BrulionMobileI18n.t(loc, "gym.log_set_action"),
            primary = true,
            modifier = Modifier.testTag("gym-log-set-button"),
        ) {
            controller.logGymSet()
        }
    }

    // Log bodyweight card
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
            .background(p.layer2)
            .padding(14.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        DomainTextField(
            value = state.gymBodyweightInput,
            onValueChange = controller::updateGymBodyweightInput,
            placeholder = BrulionMobileI18n.t(loc, "gym.bodyweight_placeholder"),
            accessibilityLabel = BrulionMobileI18n.t(loc, "gym.bodyweight_placeholder"),
            modifier = Modifier.fillMaxWidth().testTag("gym-bodyweight-input"),
        )
        CompactActionButton(
            label = BrulionMobileI18n.t(loc, "gym.log_weight_action"),
            primary = false,
            modifier = Modifier.testTag("gym-log-weight-button"),
        ) {
            controller.logGymWeight()
        }
    }

    if (summary == null || (summary.sessionCount == 0 && summary.personalRecords.isEmpty() && summary.muscleVolume.isEmpty())) {
        DomainEmptyCard(BrulionMobileI18n.t(loc, "gym.empty"))
        return
    }

    if (summary.personalRecords.isNotEmpty()) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
                .background(p.layer2)
                .padding(14.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text(BrulionMobileI18n.t(loc, "gym.records"), color = p.inkMuted, style = MaterialTheme.typography.labelMedium)
            summary.personalRecords.forEach { pr ->
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(pr.exerciseName, color = p.ink, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.weight(1f))
                    DomainBadge("${BrulionFormatters.oneDecimal(pr.maxWeightKg)} kg", p.amberTint, p.amber)
                }
            }
        }
    }

    if (summary.muscleVolume.isNotEmpty()) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
                .background(p.layer2)
                .padding(14.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text(BrulionMobileI18n.t(loc, "gym.volume"), color = p.inkMuted, style = MaterialTheme.typography.labelMedium)
            summary.muscleVolume.forEach { mv ->
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(mv.muscle, color = p.ink, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.weight(1f))
                    Text(
                        "${BrulionFormatters.oneDecimal(mv.effectiveSets)} · ${BrulionFormatters.oneDecimal(mv.tonnageKg)} kg",
                        color = p.inkMuted,
                        style = MaterialTheme.typography.labelSmall,
                    )
                }
            }
        }
    }
}

@Composable
internal fun CanvasDomainContent(
    controller: BrulionMobileController,
    state: MobileUiState,
) {
    val p = LocalBrulionPalette.current
    val loc = state.locale

    state.domainErrors["canvas"]?.let { DomainErrorCard(it) }

    state.selectedCanvasSummary?.let { info ->
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
                .background(p.layer2)
                .padding(14.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            Text(BrulionFormatters.fileDisplayName(info.path), color = p.ink, style = MaterialTheme.typography.titleMedium)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                DomainBadge("${BrulionMobileI18n.t(loc, "canvas.nodes")}: ${info.nodeCount}", p.violetTint, p.violet)
                DomainBadge("${BrulionMobileI18n.t(loc, "canvas.edges")}: ${info.edgeCount}", p.layer3, p.linkBlue)
                if (info.elementCount > 0) {
                    DomainBadge("${BrulionMobileI18n.t(loc, "canvas.elements")}: ${info.elementCount}", p.greenTint, p.green)
                }
            }
        }
    }

    if (state.canvases.isEmpty()) {
        DomainEmptyCard(BrulionMobileI18n.t(loc, "canvas.empty"))
    } else {
        state.canvases.forEachIndexed { idx, item ->
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .defaultMinSize(minHeight = BrulionMobileMetrics.ComfortableTouchTarget)
                    .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
                    .background(p.layer2)
                    .testTag("canvas-item-$idx")
                    .clickable(role = Role.Button) { controller.inspectCanvas(item.path) }
                    .padding(14.dp),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    Text(item.name, color = p.ink, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text(item.path, color = p.inkFaint, style = MaterialTheme.typography.labelSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
        }
    }

    InteractiveCanvasBoardCard(controller = controller, state = state)
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun BasesDomainContent(
    controller: BrulionMobileController,
    state: MobileUiState,
) {
    val p = LocalBrulionPalette.current
    val loc = state.locale

    state.domainErrors["bases"]?.let { DomainErrorCard(it) }

    if (state.bases.isEmpty()) {
        DomainEmptyCard(BrulionMobileI18n.t(loc, "bases.empty"))
        return
    }

    state.bases.forEachIndexed { idx, item ->
        val isSelected = state.activeBaseEvaluation?.path == item.path
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .defaultMinSize(minHeight = BrulionMobileMetrics.ComfortableTouchTarget)
                .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
                .background(if (isSelected) p.layer3 else p.layer2)
                .testTag("base-item-$idx")
                .semantics { selected = isSelected }
                .clickable(role = Role.Button) { controller.evaluateBase(item.path) }
                .padding(14.dp),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text(item.name, color = p.ink, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(item.path, color = p.inkFaint, style = MaterialTheme.typography.labelSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
    }

    val eval = state.activeBaseEvaluation
    if (eval == null) {
        Text(BrulionMobileI18n.t(loc, "bases.evaluate_hint"), color = p.inkMuted, style = MaterialTheme.typography.labelMedium)
        return
    }

    val visibleRows = controller.visibleBaseRows()

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
            .background(p.layer2)
            .padding(14.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        FlowRow(
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            DomainBadge("${BrulionMobileI18n.t(loc, "bases.columns")}: ${eval.columns.size}", p.violetTint, p.violet)
            DomainBadge("${BrulionMobileI18n.t(loc, "bases.rows")}: ${visibleRows.size}", p.greenTint, p.green)
            if (state.baseDirty) {
                Box(modifier = Modifier.testTag("bases-dirty-badge")) {
                    DomainBadge(BrulionMobileI18n.t(loc, "bases.dirty"), p.amberTint, p.amber)
                }
            }
        }

        if (state.baseSaveError.isNotBlank()) {
            Box(modifier = Modifier.testTag("bases-save-error")) {
                DomainErrorCard(state.baseSaveError)
            }
        }
        if (state.baseSaveNotice.isNotBlank()) {
            Text(
                text = state.baseSaveNotice,
                color = p.green,
                style = MaterialTheme.typography.labelMedium,
                modifier = Modifier
                    .testTag("bases-save-notice")
                    .semantics { liveRegion = LiveRegionMode.Polite },
            )
        }

        // Filter input
        DomainTextField(
            value = state.baseFilterQuery,
            onValueChange = controller::updateBaseFilterQuery,
            placeholder = BrulionMobileI18n.t(loc, "bases.filter_placeholder"),
            accessibilityLabel = BrulionMobileI18n.t(loc, "bases.filter_placeholder"),
            modifier = Modifier
                .fillMaxWidth()
                .testTag("bases-filter-input"),
        )

        // Sortable column header chips
        if (eval.columns.isNotEmpty()) {
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                eval.columns.forEach { col ->
                    val isSorted = state.baseSortColumn == col.key
                    val arrow = when {
                        !isSorted -> ""
                        state.baseSortAscending -> " ↑"
                        else -> " ↓"
                    }
                    val sortA11y = if (isSorted && state.baseSortAscending) {
                        "${col.label}, ${BrulionMobileI18n.t(loc, "bases.sort_asc")}"
                    } else if (isSorted) {
                        "${col.label}, ${BrulionMobileI18n.t(loc, "bases.sort_desc")}"
                    } else {
                        col.label
                    }
                    Surface(
                        shape = RoundedCornerShape(BrulionMobileMetrics.RadiusSm),
                        color = if (isSorted) p.coralTint else p.layer3,
                        modifier = Modifier
                            .defaultMinSize(minHeight = BrulionMobileMetrics.MinTouchTarget)
                            .testTag("bases-sort-${col.key}")
                            .semantics {
                                selected = isSorted
                                contentDescription = sortA11y
                            }
                            .clickable(role = Role.Button) { controller.toggleBaseSort(col.key) },
                    ) {
                        Box(Modifier.padding(horizontal = 10.dp), contentAlignment = Alignment.Center) {
                            Text(
                                text = "${col.label}$arrow",
                                color = if (isSorted) p.coralText else p.inkMuted,
                                style = MaterialTheme.typography.labelSmall,
                                maxLines = 1,
                                softWrap = false,
                            )
                        }
                    }
                }
            }
        }

        // Save / discard controls
        FlowRow(
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            CompactActionButton(
                label = BrulionMobileI18n.t(loc, if (state.baseSaving) "bases.saving" else "bases.save"),
                primary = state.baseDirty,
                modifier = Modifier.testTag("bases-save-btn"),
            ) {
                controller.saveBaseChanges()
            }
            if (state.baseDirty) {
                CompactActionButton(
                    label = BrulionMobileI18n.t(loc, "bases.discard_edits"),
                    primary = false,
                    modifier = Modifier.testTag("bases-discard-btn"),
                ) {
                    controller.discardBaseEdits()
                }
            }
        }

        val labelByKey = eval.columns.associate { it.key to it.label }
        val colByKey = eval.columns.associateBy { it.key }
        if (visibleRows.isEmpty()) {
            Text(BrulionMobileI18n.t(loc, "common.no_data"), color = p.inkMuted, style = MaterialTheme.typography.bodyMedium)
        } else {
            visibleRows.forEachIndexed { rowIdx, row ->
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusSm))
                        .background(p.layer3)
                        .padding(10.dp)
                        .testTag("bases-row-$rowIdx"),
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        if (row.path.isNotBlank()) {
                            Text(
                                BrulionFormatters.fileDisplayName(row.path),
                                color = p.linkBlue,
                                style = MaterialTheme.typography.labelMedium,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                                modifier = Modifier
                                    .weight(1f)
                                    .clickable(role = Role.Button) { controller.openPage(row.path) },
                            )
                        } else {
                            Box(Modifier.weight(1f))
                        }
                        Surface(
                            shape = RoundedCornerShape(BrulionMobileMetrics.RadiusSm),
                            color = p.crimsonTint,
                            modifier = Modifier
                                .defaultMinSize(minHeight = BrulionMobileMetrics.MinTouchTarget)
                                .testTag("bases-delete-row-$rowIdx")
                                .semantics {
                                    contentDescription = "${BrulionMobileI18n.t(loc, "bases.delete_row")}: ${row.path}"
                                }
                                .clickable(role = Role.Button) { controller.deleteBaseRow(row.path) },
                        ) {
                            Box(Modifier.padding(horizontal = 10.dp), contentAlignment = Alignment.Center) {
                                Text(
                                    BrulionMobileI18n.t(loc, "bases.delete_row"),
                                    color = p.crimsonText,
                                    style = MaterialTheme.typography.labelSmall,
                                    maxLines = 1,
                                    softWrap = false,
                                )
                            }
                        }
                    }
                    val renderedKeys = if (eval.columns.isNotEmpty()) eval.columns.map { it.key } else row.cells.map { it.first }
                    val cellMap = row.cells.toMap()
                    renderedKeys.forEach { k ->
                        val v = cellMap[k].orEmpty()
                        val colMeta = colByKey[k]
                        val colLabel = labelByKey[k] ?: k
                        val isReadOnly = colMeta?.readOnly == true ||
                            k.startsWith("file.", ignoreCase = true) ||
                            k.startsWith("formula.", ignoreCase = true)
                        Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                            Text(
                                text = colLabel,
                                color = p.inkMuted,
                                style = MaterialTheme.typography.labelSmall,
                            )
                            if (isReadOnly) {
                                Text(
                                    text = v.ifBlank { "—" },
                                    color = p.inkFaint,
                                    style = MaterialTheme.typography.bodyMedium,
                                    modifier = Modifier.testTag("bases-cell-ro-$rowIdx-$k"),
                                )
                            } else {
                                DomainTextField(
                                    value = v,
                                    onValueChange = { updated -> controller.editBaseCell(row.path, k, updated) },
                                    placeholder = colLabel,
                                    accessibilityLabel = "${BrulionFormatters.fileDisplayName(row.path)} $colLabel: $v",
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .testTag("bases-cell-$rowIdx-$k"),
                                )
                            }
                        }
                    }
                }
            }
        }

        // Add row input + button
        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            DomainTextField(
                value = state.baseNewRowPathInput,
                onValueChange = controller::updateBaseNewRowPathInput,
                placeholder = BrulionMobileI18n.t(loc, "bases.add_row_placeholder"),
                accessibilityLabel = BrulionMobileI18n.t(loc, "bases.add_row_placeholder"),
                modifier = Modifier
                    .fillMaxWidth()
                    .testTag("bases-add-row-input"),
            )
            CompactActionButton(
                label = BrulionMobileI18n.t(loc, "bases.add_row"),
                primary = false,
                modifier = Modifier.testTag("bases-add-row-btn"),
            ) {
                controller.addBaseRow()
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun AttachmentsDomainContent(
    controller: BrulionMobileController,
    state: MobileUiState,
) {
    val p = LocalBrulionPalette.current
    val loc = state.locale

    state.domainErrors["attachments"]?.let { DomainErrorCard(it) }

    DomainTextField(
        value = state.attachmentFilter,
        onValueChange = controller::updateAttachmentFilter,
        placeholder = BrulionMobileI18n.t(loc, "attachments.filter_placeholder"),
        accessibilityLabel = BrulionMobileI18n.t(loc, "attachments.filter_placeholder"),
        modifier = Modifier.fillMaxWidth().testTag("attachments-filter-input"),
    )

    val q = state.attachmentFilter.trim().lowercase()
    val filtered = if (q.isEmpty()) {
        state.attachments
    } else {
        state.attachments.filter {
            it.fileName.lowercase().contains(q) || it.extension.lowercase().contains(q) || it.relPath.lowercase().contains(q)
        }
    }

    if (filtered.isEmpty()) {
        DomainEmptyCard(BrulionMobileI18n.t(loc, "attachments.empty"))
        return
    }

    filtered.forEachIndexed { idx, att ->
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
                .background(p.layer2)
                .padding(14.dp)
                .testTag("attachment-card-$idx"),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(att.fileName, color = p.ink, style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis)
                if (att.extension.isNotBlank()) {
                    DomainBadge(att.extension.uppercase(), p.violetTint, p.violet)
                }
            }
            Text(
                "${BrulionFormatters.byteSize(att.sizeBytes)} · ${att.relPath}",
                color = p.inkFaint,
                style = MaterialTheme.typography.labelSmall,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            if (att.referencedBy.isEmpty()) {
                Text(BrulionMobileI18n.t(loc, "attachments.unreferenced"), color = p.inkMuted, style = MaterialTheme.typography.labelSmall)
            } else {
                Text(BrulionMobileI18n.t(loc, "attachments.referenced_by"), color = p.inkMuted, style = MaterialTheme.typography.labelSmall)
                FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    att.referencedBy.forEach { notePath ->
                        Surface(
                            shape = CircleShape,
                            color = p.layer3,
                            modifier = Modifier
                                .defaultMinSize(minHeight = BrulionMobileMetrics.MinTouchTarget)
                                .clickable(role = Role.Button) { controller.openPage(notePath) },
                        ) {
                            Box(Modifier.padding(horizontal = 12.dp), contentAlignment = Alignment.Center) {
                                Text(BrulionFormatters.fileDisplayName(notePath), color = p.linkBlue, style = MaterialTheme.typography.labelSmall, maxLines = 1)
                            }
                        }
                    }
                }
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun ProjectsDomainContent(
    controller: BrulionMobileController,
    state: MobileUiState,
) {
    val p = LocalBrulionPalette.current
    val loc = state.locale

    state.domainErrors["projects"]?.let { DomainErrorCard(it) }

    CodeDiffViewerCard(controller = controller, state = state)
    CodePtyPanelCard(controller = controller, state = state)

    if (state.codeProjects.isEmpty() && state.projectThreads.isEmpty()) {
        DomainEmptyCard(BrulionMobileI18n.t(loc, "projects.empty"))
        return
    }

    if (state.codeProjects.isNotEmpty()) {
        Text(BrulionMobileI18n.t(loc, "projects.projects_heading"), color = p.inkMuted, style = MaterialTheme.typography.labelMedium)
        state.codeProjects.forEach { proj ->
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
                    .background(p.layer2)
                    .padding(14.dp),
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Text(proj.title, color = p.ink, style = MaterialTheme.typography.titleMedium)
                if (proj.path.isNotBlank()) {
                    Text(proj.path, color = p.inkFaint, style = MaterialTheme.typography.labelSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
        }
    }

    if (state.projectThreads.isNotEmpty()) {
        Text(BrulionMobileI18n.t(loc, "projects.threads_heading"), color = p.inkMuted, style = MaterialTheme.typography.labelMedium)
        state.projectThreads.forEach { thr ->
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
                    .background(p.layer2)
                    .padding(14.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Text(thr.title, color = p.ink, style = MaterialTheme.typography.titleMedium)
                FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    if (thr.agent.isNotBlank()) DomainBadge(thr.agent, p.violetTint, p.violet)
                    if (thr.projectId.isNotBlank()) DomainBadge(thr.projectId, p.layer3, p.linkBlue)
                    if (thr.turnCount > 0) DomainBadge("${BrulionMobileI18n.t(loc, "projects.turns")}: ${thr.turnCount}", p.layer3, p.inkMuted)
                }
                if (thr.updatedAt.isNotBlank()) {
                    Text(BrulionFormatters.shortTimestamp(thr.updatedAt), color = p.inkFaint, style = MaterialTheme.typography.labelSmall)
                }
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun ExtensionsDomainContent(
    controller: BrulionMobileController,
    state: MobileUiState,
) {
    val p = LocalBrulionPalette.current
    val loc = state.locale

    state.domainErrors["extensions"]?.let { DomainErrorCard(it) }

    if (state.extensions.isEmpty()) {
        DomainEmptyCard(BrulionMobileI18n.t(loc, "ext.empty"))
        return
    }

    state.extensions.forEach { ext ->
        ExtensionCard(
            ext = ext,
            locale = loc,
            onOpen = { controller.selectExtension(ext.id) },
            onToggle = { controller.toggleExtension(ext.id, !ext.enabled) },
        )
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun ExtensionDetailContent(
    controller: BrulionMobileController,
    state: MobileUiState,
) {
    val p = LocalBrulionPalette.current
    val loc = state.locale

    state.domainErrors["extension"]?.let { DomainErrorCard(it) }
    val ext = state.extensions.firstOrNull { it.id == state.activeExtensionId }
    if (ext != null) {
        ExtensionCard(
            ext = ext,
            locale = loc,
            onOpen = null,
            onToggle = { controller.toggleExtension(ext.id, !ext.enabled) },
        )
    } else {
        DomainEmptyCard(state.activeExtensionId)
    }

    ExtensionViewTreeSection(controller = controller, state = state)

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
            .background(p.layer2)
            .padding(14.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        DomainTextField(
            value = state.extensionCommandInput,
            onValueChange = controller::updateExtensionCommandInput,
            placeholder = BrulionMobileI18n.t(loc, "ext.command_placeholder"),
            accessibilityLabel = BrulionMobileI18n.t(loc, "ext.command_placeholder"),
            modifier = Modifier.fillMaxWidth().testTag("ext-command-input"),
        )
        CompactActionButton(
            label = BrulionMobileI18n.t(loc, "ext.run_command"),
            primary = true,
            modifier = Modifier.testTag("ext-run-command-button"),
        ) {
            controller.runExtensionCommand()
        }
        if (state.extensionCommandMessage.isNotBlank()) {
            Text(
                text = state.extensionCommandMessage,
                color = p.inkMuted,
                style = MaterialTheme.typography.bodyMedium,
                modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
            )
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun ExtensionCard(
    ext: ExtensionItem,
    locale: MobileLocale,
    onOpen: (() -> Unit)?,
    onToggle: () -> Unit,
) {
    val p = LocalBrulionPalette.current
    val kindLabel = when (ext.kind.lowercase()) {
        "wasmplugin", "wasm" -> BrulionMobileI18n.t(locale, "ext.wasm")
        "luaunote", "luau" -> BrulionMobileI18n.t(locale, "ext.luau")
        else -> BrulionMobileI18n.t(locale, "ext.builtin")
    }
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
            .background(p.layer2)
            .padding(14.dp)
            .testTag("ext-card-${ext.id}"),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(ext.name, color = p.ink, style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f))
            DomainBadge(
                text = BrulionMobileI18n.t(locale, if (ext.enabled) "ext.enabled" else "ext.disabled"),
                background = if (ext.enabled) p.greenTint else p.layer3,
                foreground = if (ext.enabled) p.green else p.inkMuted,
            )
        }
        if (ext.description.isNotBlank()) {
            Text(ext.description, color = p.inkMuted, style = MaterialTheme.typography.bodyMedium)
        }
        FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            DomainBadge(kindLabel, p.violetTint, p.violet)
            DomainBadge(
                text = BrulionMobileI18n.t(locale, if (ext.approved) "ext.approved" else "ext.pending_approval"),
                background = if (ext.approved) p.layer3 else p.amberTint,
                foreground = if (ext.approved) p.inkMuted else p.amber,
            )
        }
        if (ext.declaredPermissions.isNotEmpty()) {
            Text(
                "${BrulionMobileI18n.t(locale, "ext.permissions")}: ${ext.declaredPermissions.joinToString(", ")}",
                color = p.inkFaint,
                style = MaterialTheme.typography.labelSmall,
            )
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            CompactActionButton(
                label = BrulionMobileI18n.t(locale, if (ext.enabled) "ext.disable" else "ext.enable"),
                primary = !ext.enabled,
                modifier = Modifier.testTag("ext-toggle-${ext.id}"),
                onClick = onToggle,
            )
            if (onOpen != null) {
                CompactActionButton(
                    label = BrulionMobileI18n.t(locale, "ext.open_detail"),
                    primary = false,
                    modifier = Modifier.testTag("ext-open-${ext.id}"),
                    onClick = onOpen,
                )
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun PdfDomainContent(
    state: MobileUiState,
    controller: BrulionMobileController? = null,
) {
    val p = LocalBrulionPalette.current
    val loc = state.locale

    state.domainErrors["pdf"]?.let { DomainErrorCard(it) }
    val info = state.pdfInfo
    if (info == null || (info.path.isBlank() && state.pdfViewerPath.isBlank() && info.annotationCount == 0)) {
        if (state.pdfViewerPath.isBlank()) {
            DomainEmptyCard(BrulionMobileI18n.t(loc, "pdf.empty"))
            return
        }
    }

    if (info != null) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
                .background(p.layer2)
                .padding(14.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text(
                text = BrulionFormatters.fileDisplayName(info.path.ifBlank { state.pdfViewerPath })
                    .ifBlank { BrulionMobileI18n.t(loc, "nav.pdf") },
                color = p.ink,
                style = MaterialTheme.typography.titleMedium,
            )
            if (info.path.isNotBlank()) {
                Text(info.path, color = p.inkFaint, style = MaterialTheme.typography.labelSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                DomainBadge("${BrulionMobileI18n.t(loc, "pdf.annotations")}: ${info.annotationCount}", p.violetTint, p.violet)
                info.pageCount?.let { pages ->
                    DomainBadge("${BrulionMobileI18n.t(loc, "pdf.pages")}: $pages", p.layer3, p.inkMuted)
                }
                info.sizeBytes?.let { sz ->
                    DomainBadge("${BrulionMobileI18n.t(loc, "pdf.file_size")}: ${BrulionFormatters.byteSize(sz)}", p.layer3, p.linkBlue)
                }
            }
        }
    }

    // Host-wired PDF rendering controls (prev/next page, zoom, render via host_pdf_codec_required)
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
            .background(p.layer2)
            .padding(14.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        val pageLabel = buildString {
            append(BrulionMobileI18n.t(loc, "pdf.page_indicator"))
            append(' ')
            append(state.pdfCurrentPage)
            info?.pageCount?.takeIf { it > 0 }?.let { total ->
                append(" / ")
                append(total)
            }
        }
        FlowRow(
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            CompactActionButton(
                label = BrulionMobileI18n.t(loc, "pdf.prev_page"),
                primary = false,
                modifier = Modifier.testTag("pdf-prev-page-btn"),
            ) {
                controller?.pdfPrevPage()
            }
            Box(
                modifier = Modifier
                    .defaultMinSize(minHeight = BrulionMobileMetrics.MinTouchTarget)
                    .testTag("pdf-page-indicator"),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    text = pageLabel,
                    color = p.ink,
                    style = MaterialTheme.typography.labelMedium,
                    maxLines = 1,
                    softWrap = false,
                )
            }
            CompactActionButton(
                label = BrulionMobileI18n.t(loc, "pdf.next_page"),
                primary = false,
                modifier = Modifier.testTag("pdf-next-page-btn"),
            ) {
                controller?.pdfNextPage()
            }
            CompactActionButton(
                label = BrulionMobileI18n.t(loc, "pdf.zoom_out"),
                primary = false,
                modifier = Modifier.testTag("pdf-zoom-out-btn"),
            ) {
                controller?.pdfZoomOut()
            }
            Box(
                modifier = Modifier
                    .defaultMinSize(minHeight = BrulionMobileMetrics.MinTouchTarget)
                    .testTag("pdf-zoom-label"),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    text = "${state.pdfZoomPercent}%",
                    color = p.inkMuted,
                    style = MaterialTheme.typography.labelSmall,
                    maxLines = 1,
                    softWrap = false,
                )
            }
            CompactActionButton(
                label = BrulionMobileI18n.t(loc, "pdf.zoom_in"),
                primary = false,
                modifier = Modifier.testTag("pdf-zoom-in-btn"),
            ) {
                controller?.pdfZoomIn()
            }
            CompactActionButton(
                label = BrulionMobileI18n.t(loc, "pdf.render_page"),
                primary = true,
                modifier = Modifier.testTag("pdf-render-effect-btn"),
            ) {
                controller?.renderPdfPageWithHostEffect()
            }
        }

        if (state.pdfRenderError.isNotBlank()) {
            Box(modifier = Modifier.testTag("pdf-render-error")) {
                DomainErrorCard(state.pdfRenderError)
            }
        }

        if (state.pdfRenderStatus.isNotBlank()) {
            Text(
                text = state.pdfRenderStatus,
                color = p.green,
                style = MaterialTheme.typography.labelSmall,
                modifier = Modifier
                    .testTag("pdf-render-status")
                    .semantics { liveRegion = LiveRegionMode.Polite },
            )
        }

        val pngBytes = state.pdfRenderedPngBytes
        val bitmap = remember(pngBytes, state.appLocked) {
            if (pngBytes != null && !state.appLocked && BrulionPdfPngValidator.validatePngBytes(pngBytes) != null) {
                decodePngImageBitmap(pngBytes)
            } else {
                null
            }
        }
        if (bitmap != null) {
            Image(
                bitmap = bitmap,
                contentDescription = "$pageLabel (${state.pdfRenderedWidth}×${state.pdfRenderedHeight})",
                contentScale = ContentScale.FillWidth,
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusSm))
                    .background(p.layer3)
                    .testTag("pdf-rendered-image"),
            )
        } else if (state.pdfRenderError.isBlank()) {
            Text(
                text = BrulionMobileI18n.t(loc, "pdf.no_preview"),
                color = p.inkMuted,
                style = MaterialTheme.typography.bodyMedium,
                modifier = Modifier.testTag("pdf-no-preview"),
            )
        }
    }
}
