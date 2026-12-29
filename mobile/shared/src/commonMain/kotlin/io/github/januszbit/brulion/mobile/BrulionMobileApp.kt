package io.github.januszbit.brulion.mobile

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.AttachFile
import androidx.compose.material.icons.outlined.AutoAwesome
import androidx.compose.material.icons.outlined.Book
import androidx.compose.material.icons.outlined.Brush
import androidx.compose.material.icons.outlined.CalendarMonth
import androidx.compose.material.icons.outlined.Check
import androidx.compose.material.icons.outlined.CheckCircle
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.Code
import androidx.compose.material.icons.outlined.DarkMode
import androidx.compose.material.icons.outlined.Description
import androidx.compose.material.icons.outlined.Extension
import androidx.compose.material.icons.outlined.FitnessCenter
import androidx.compose.material.icons.outlined.Hub
import androidx.compose.material.icons.outlined.Info
import androidx.compose.material.icons.outlined.Language
import androidx.compose.material.icons.outlined.LightMode
import androidx.compose.material.icons.outlined.Lock
import androidx.compose.material.icons.outlined.Menu
import androidx.compose.material.icons.outlined.PictureAsPdf
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.material.icons.outlined.Style
import androidx.compose.material.icons.outlined.TableChart
import androidx.compose.material.icons.outlined.Tag
import androidx.compose.material.icons.outlined.TaskAlt
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.password
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.semantics.toggleableState
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withLink
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/**
 * Default four destinations in the Phone Floating Pill (`docs/REDESIGN.md` "Decided with the author"):
 * Journal, Tasks, Search, Agents (no "+" capture button on the pill).
 */
private val PhonePillDestinations = listOf(
    MobileDestination.Journal,
    MobileDestination.Tasks,
    MobileDestination.Search,
    MobileDestination.Agents,
)

/** Secondary places listed in the single-column Phone Left Drawer (covers all remaining canonical DestinationKind views). */
private val DrawerSecondaryDestinations = listOf(
    MobileDestination.AllPages,
    MobileDestination.Calendar,
    MobileDestination.Habits,
    MobileDestination.Flashcards,
    MobileDestination.Gym,
    MobileDestination.Canvas,
    MobileDestination.Bases,
    MobileDestination.Tags,
    MobileDestination.Graph,
    MobileDestination.Attachments,
    MobileDestination.Projects,
    MobileDestination.Extensions,
    MobileDestination.Extension,
    MobileDestination.Pdf,
    MobileDestination.WebViewer,
)

@Composable
fun BrulionMobileApp(
    controller: BrulionMobileController,
    modifier: Modifier = Modifier,
    onPickDocument: (() -> Unit)? = null,
) {
    val state = controller.state
    BrulionMobileTheme(darkTheme = state.darkTheme) {
        val p = LocalBrulionPalette.current
        BoxWithConstraints(
            modifier = modifier
                .fillMaxSize()
                .background(p.ground),
        ) {
            if (state.appLocked) {
                AppLockCover(
                    controller = controller,
                    state = state,
                )
                return@BoxWithConstraints
            }

            val isPhone = BrulionLayoutClassifier.usesPhoneShell(maxWidth, maxHeight)
            if (isPhone) {
                PhoneShell(
                    controller = controller,
                    state = state,
                    viewportWidth = maxWidth,
                )
            } else {
                TabletShell(controller = controller, state = state, viewportWidth = maxWidth)
            }

            state.activeAuxiliaryView?.let { auxView ->
                AuxiliaryViewOverlay(
                    view = auxView,
                    controller = controller,
                    state = state,
                    onPickDocument = onPickDocument,
                )
            }

            if (state.pendingLeave != null) {
                UnsavedChangesModal(
                    locale = state.locale,
                    onSave = controller::confirmSaveAndLeave,
                    onDiscard = controller::confirmDiscardAndLeave,
                    onCancel = controller::cancelPendingLeave,
                )
            }
        }
    }
}

/**
 * Full-screen App Lock cover replacing ALL 21 views, drawers, inspector, and modals whenever
 * audited Rust `lock.status` reports `locked == true`. Zero note titles or content are composed.
 */
@Composable
private fun AppLockCover(
    controller: BrulionMobileController,
    state: MobileUiState,
) {
    val p = LocalBrulionPalette.current
    val loc = state.locale

    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(p.ground)
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 20.dp, vertical = 16.dp)
            .testTag("app-lock-cover"),
        contentAlignment = Alignment.Center,
    ) {
        Column(
            modifier = Modifier
                .widthIn(max = 460.dp)
                .fillMaxWidth()
                .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusXl))
                .background(p.layer2)
                .border(1.dp, p.borderStrong, RoundedCornerShape(BrulionMobileMetrics.RadiusXl))
                .padding(horizontal = 22.dp, vertical = 18.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Box(
                modifier = Modifier
                    .size(48.dp)
                    .clip(CircleShape)
                    .background(p.coralTint),
                contentAlignment = Alignment.Center,
            ) {
                Icon(
                    imageVector = Icons.Outlined.Lock,
                    contentDescription = BrulionMobileI18n.t(loc, "lock.cover_title"),
                    tint = p.coralText,
                    modifier = Modifier.size(24.dp),
                )
            }
            Text(
                text = BrulionMobileI18n.t(loc, "lock.cover_title"),
                color = p.ink,
                style = MaterialTheme.typography.headlineSmall,
                modifier = Modifier.semantics { heading() },
            )
            Text(
                text = BrulionMobileI18n.t(loc, "lock.cover_subtitle"),
                color = p.inkMuted,
                style = MaterialTheme.typography.bodyMedium,
            )
            if (state.lockHint.isNotBlank()) {
                Text(
                    text = "${BrulionMobileI18n.t(loc, "lock.hint_prefix")}: ${state.lockHint}",
                    color = p.inkFaint,
                    style = MaterialTheme.typography.labelMedium,
                )
            }

            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .defaultMinSize(minHeight = BrulionMobileMetrics.ComfortableTouchTarget)
                    .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
                    .background(p.layer3)
                    .border(1.dp, if (state.lockError.isNotEmpty()) p.crimson else p.borderStrong, RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
                    .padding(horizontal = 14.dp, vertical = 12.dp),
                contentAlignment = Alignment.CenterStart,
            ) {
                if (state.lockPinInput.isEmpty()) {
                    Text(
                        text = BrulionMobileI18n.t(loc, "lock.pin_placeholder"),
                        color = p.inkFaint,
                        style = MaterialTheme.typography.bodyMedium,
                    )
                }
                val pinLabel = BrulionMobileI18n.t(loc, "lock.pin_placeholder")
                BasicTextField(
                    value = state.lockPinInput,
                    onValueChange = controller::updateLockPinInput,
                    singleLine = true,
                    visualTransformation = PasswordVisualTransformation(),
                    textStyle = MaterialTheme.typography.bodyMedium.copy(color = p.ink),
                    cursorBrush = SolidColor(p.coral),
                    modifier = Modifier
                        .fillMaxWidth()
                        .testTag("app-lock-pin-input")
                        .semantics {
                            password()
                            contentDescription = pinLabel
                        },
                )
            }

            if (state.lockError.isNotEmpty()) {
                val backoffSuffix = if (state.lockRetryAfterMs > 0L) {
                    val secs = (state.lockRetryAfterMs + 999L) / 1000L
                    " (${secs}s)"
                } else {
                    ""
                }
                Text(
                    text = "${state.lockError}$backoffSuffix",
                    color = p.crimsonText,
                    style = MaterialTheme.typography.labelMedium,
                    modifier = Modifier
                        .testTag("app-lock-error")
                        .semantics { liveRegion = LiveRegionMode.Assertive },
                )
            }

            Surface(
                shape = RoundedCornerShape(BrulionMobileMetrics.RadiusMd),
                color = p.coral,
                modifier = Modifier
                    .fillMaxWidth()
                    .defaultMinSize(minHeight = BrulionMobileMetrics.ComfortableTouchTarget)
                    .testTag("app-lock-unlock-button")
                    .clickable(role = Role.Button) { controller.unlockAppWithPin() },
            ) {
                Box(contentAlignment = Alignment.Center, modifier = Modifier.padding(horizontal = 16.dp, vertical = 12.dp)) {
                    Text(
                        text = BrulionMobileI18n.t(loc, "lock.unlock_action"),
                        color = p.onCoral,
                        style = MaterialTheme.typography.labelLarge,
                        maxLines = 1,
                        softWrap = false,
                    )
                }
            }

            Text(
                text = "${BrulionMobileI18n.t(loc, if (state.shouldEnableFlagSecure) "lock.screen_protected_active" else "lock.screen_protected_inactive")} · ${BrulionMobileI18n.t(loc, "reminders.locked_title")}",
                color = p.inkFaint,
                style = MaterialTheme.typography.labelSmall,
                modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
            )
        }
    }
}

@Composable
private fun PhoneShell(
    controller: BrulionMobileController,
    state: MobileUiState,
    viewportWidth: Dp,
) {
    val p = LocalBrulionPalette.current
    val inNoteEditor = state.destination == MobileDestination.Page
    val leftDrawerWidth = minOf(308.dp, (viewportWidth - 56.dp).coerceAtLeast(240.dp))
    val inspectorDrawerWidth = minOf(316.dp, (viewportWidth - 56.dp).coerceAtLeast(240.dp))

    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(p.ground)
            .testTag("phone-shell"),
    ) {
        Column(modifier = Modifier.fillMaxSize()) {
            PhoneAppBar(controller = controller, state = state)

            Box(
                modifier = Modifier
                    .weight(1f)
                    .fillMaxWidth()
                    .background(p.ground),
            ) {
                ActiveDestinationContent(
                    controller = controller,
                    state = state,
                    bottomInsetPadding = if (inNoteEditor) 76.dp else 96.dp,
                )
            }
        }

        // One bar at the bottom (`DESIGN.md` "Phone"):
        // - In Page Editor: keyboard-docked editing toolbar replaces the floating pill
        // - Elsewhere: 60 dp Floating Pill 12 dp above bottom edge
        if (inNoteEditor) {
            EditorBottomToolbar(
                state = state,
                onAddBlock = controller::addBlockAfterActive,
                onToggleTask = { controller.toggleBlockTask(state.activeLineIdx) },
                onDiscard = controller::discardCurrentEdits,
                onSave = { controller.saveCurrentPage() },
                modifier = Modifier
                    .align(Alignment.BottomCenter)
                    .imePadding(),
            )
        } else {
            FloatingNavPill(
                locale = state.locale,
                current = state.destination,
                overdueCount = state.overdueTaskCount,
                onSelect = controller::navigate,
                modifier = Modifier
                    .align(Alignment.BottomCenter)
                    .padding(horizontal = BrulionMobileMetrics.NavPillMargin, vertical = BrulionMobileMetrics.NavPillMargin),
            )
        }

        // Right-edge Inspector handle (visible 8 x 40 dp pill at mid-height per DESIGN.md)
        if (!state.drawerOpen && !state.inspectorOpen) {
            val handleLabel = BrulionMobileI18n.t(state.locale, "a11y.inspector_handle")
            Box(
                modifier = Modifier
                    .align(Alignment.CenterEnd)
                    .defaultMinSize(minWidth = 28.dp, minHeight = 56.dp)
                    .testTag("inspector-edge-handle")
                    .semantics {
                        contentDescription = handleLabel
                        role = Role.Button
                    }
                    .clickable(role = Role.Button, onClickLabel = handleLabel) { controller.setInspectorOpen(true) }
                    .padding(end = 3.dp),
                contentAlignment = Alignment.CenterEnd,
            ) {
                Box(
                    modifier = Modifier
                        .width(5.dp)
                        .height(40.dp)
                        .clip(CircleShape)
                        .background(p.borderStrong),
                )
            }
        }

        // Left single-column navigation drawer (`docs/REDESIGN.md` "Drawer (phone)")
        if (state.drawerOpen) {
            val closeDrawerLabel = BrulionMobileI18n.t(state.locale, "a11y.close_drawer")
            Box(
                modifier = Modifier
                    .fillMaxSize()
                    .background(p.scrimDrawer)
                    .testTag("drawer-backdrop")
                    .semantics {
                        contentDescription = closeDrawerLabel
                        role = Role.Button
                    }
                    .clickable(role = Role.Button, onClickLabel = closeDrawerLabel) { controller.setDrawerOpen(false) },
            ) {
                PhoneLeftDrawer(
                    controller = controller,
                    state = state,
                    modifier = Modifier
                        .align(Alignment.CenterStart)
                        .fillMaxHeight()
                        .width(leftDrawerWidth)
                        .testTag("phone-left-drawer")
                        .clickable(enabled = false) {},
                )
            }
        }

        // Right Inspector drawer
        if (state.inspectorOpen) {
            val closeInspLabel = BrulionMobileI18n.t(state.locale, "insp.close")
            Box(
                modifier = Modifier
                    .fillMaxSize()
                    .background(p.scrimDrawer)
                    .testTag("inspector-backdrop")
                    .semantics {
                        contentDescription = closeInspLabel
                        role = Role.Button
                    }
                    .clickable(role = Role.Button, onClickLabel = closeInspLabel) { controller.setInspectorOpen(false) },
            ) {
                PhoneInspectorDrawer(
                    controller = controller,
                    state = state,
                    modifier = Modifier
                        .align(Alignment.CenterEnd)
                        .fillMaxHeight()
                        .width(inspectorDrawerWidth)
                        .testTag("phone-inspector-drawer")
                        .clickable(enabled = false) {},
                )
            }
        }
    }
}

@Composable
private fun TabletShell(
    controller: BrulionMobileController,
    state: MobileUiState,
    viewportWidth: Dp,
) {
    val p = LocalBrulionPalette.current
    val loc = state.locale
    val treeWidth = when {
        viewportWidth < 760.dp -> 180.dp
        viewportWidth < 960.dp -> BrulionMobileMetrics.TreeWidthCompact
        else -> BrulionMobileMetrics.TreeWidth
    }
    Row(
        modifier = Modifier
            .fillMaxSize()
            .background(p.ground)
            .testTag("tablet-shell"),
    ) {
        // 188 dp Navigation Rail (Layer 0) — fits full EN/PL/DE labels cleanly in 1024x768
        Column(
            modifier = Modifier
                .width(BrulionMobileMetrics.RailWidth)
                .fillMaxHeight()
                .background(p.layer0)
                .padding(vertical = 8.dp, horizontal = 8.dp)
                .testTag("tablet-rail"),
            horizontalAlignment = Alignment.Start,
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(36.dp)
                    .padding(start = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Row(
                    modifier = Modifier.weight(1f),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Box(
                        modifier = Modifier
                            .size(30.dp)
                            .clip(RoundedCornerShape(8.dp))
                            .background(p.coral),
                        contentAlignment = Alignment.Center,
                    ) {
                        Text(
                            "B",
                            color = p.onCoral,
                            style = MaterialTheme.typography.titleMedium,
                            fontWeight = FontWeight.Bold,
                        )
                    }
                    Text(
                        text = state.vaultName,
                        color = p.ink,
                        style = MaterialTheme.typography.titleMedium,
                        maxLines = 1,
                        softWrap = false,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                IconButton(
                    onClick = controller::toggleTheme,
                    modifier = Modifier.size(36.dp),
                ) {
                    Icon(
                        imageVector = if (state.darkTheme) Icons.Outlined.LightMode else Icons.Outlined.DarkMode,
                        contentDescription = BrulionMobileI18n.t(loc, "appbar.switch_theme"),
                        tint = p.inkMuted,
                        modifier = Modifier.size(18.dp),
                    )
                }
            }
            Column(
                modifier = Modifier
                    .weight(1f)
                    .fillMaxWidth()
                    .verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(2.dp),
                horizontalAlignment = Alignment.Start,
            ) {
                (PhonePillDestinations + DrawerSecondaryDestinations + MobileDestination.Settings).forEach { dest ->
                    val selected = state.destination == dest ||
                        (dest == MobileDestination.AllPages && state.destination == MobileDestination.Page)
                    val destLbl = BrulionMobileI18n.destinationLabel(loc, dest)
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .defaultMinSize(minHeight = 32.dp)
                            .clip(RoundedCornerShape(8.dp))
                            .background(if (selected) p.coralTint else p.layer0)
                            .semantics {
                                this.selected = selected
                                role = Role.Tab
                                contentDescription = destLbl
                            }
                            .clickable(role = Role.Tab) { controller.navigate(dest) }
                            .padding(horizontal = 8.dp, vertical = 4.dp)
                            .testTag("tablet-rail-item-${dest.id}"),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Icon(
                            imageVector = iconForDestination(dest),
                            contentDescription = null,
                            tint = if (selected) p.coralText else p.inkMuted,
                            modifier = Modifier.size(18.dp),
                        )
                        Text(
                            text = destLbl,
                            color = if (selected) p.coralText else p.inkMuted,
                            style = MaterialTheme.typography.labelMedium.copy(
                                fontSize = 12.sp,
                                lineHeight = 16.sp,
                            ),
                            maxLines = 2,
                            softWrap = true,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier
                                .weight(1f)
                                .testTag("tablet-rail-label-${dest.id}"),
                        )
                    }
                }
            }
        }

        // Page Tree Column (Layer 1)
        Column(
            modifier = Modifier
                .width(treeWidth)
                .fillMaxHeight()
                .background(p.layer1)
                .padding(14.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(state.vaultName, style = MaterialTheme.typography.titleMedium, color = p.ink)
                Surface(
                    shape = RoundedCornerShape(BrulionMobileMetrics.RadiusMd),
                    color = p.layer3,
                    modifier = Modifier
                        .defaultMinSize(minHeight = BrulionMobileMetrics.MinTouchTarget)
                        .clickable { controller.createNewPage() },
                ) {
                    Box(
                        modifier = Modifier.padding(horizontal = 12.dp),
                        contentAlignment = Alignment.Center,
                    ) {
                        Text(
                            BrulionMobileI18n.t(loc, "drawer.new_short"),
                            color = p.ink,
                            style = MaterialTheme.typography.labelMedium,
                            maxLines = 1,
                            softWrap = false,
                        )
                    }
                }
            }
            LazyColumn(
                modifier = Modifier.weight(1f),
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                items(state.pages.filter { !it.path.startsWith("journals/") }) { pg ->
                    val sel = state.destination == MobileDestination.Page && state.activePage?.path == pg.path
                    val dirty = pg.path in state.dirtyPaths
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .defaultMinSize(minHeight = BrulionMobileMetrics.MinTouchTarget)
                            .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusSm))
                            .background(if (sel) p.layer3 else p.layer1)
                            .clickable { controller.openPage(pg.path) }
                            .padding(horizontal = 10.dp, vertical = 8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        if (dirty) {
                            Box(Modifier.padding(end = 6.dp).size(7.dp).clip(CircleShape).background(p.coral))
                        }
                        Text(
                            pg.title,
                            color = if (sel) p.ink else p.inkMuted,
                            style = MaterialTheme.typography.bodyMedium,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.weight(1f),
                        )
                        if (pg.taskCount > 0) {
                            Spacer(Modifier.width(8.dp))
                            Text("${pg.taskCount}", color = p.inkMuted, style = MaterialTheme.typography.labelSmall)
                        }
                    }
                }
            }
            CryptoTcbCompactPill(locale = loc, report = state.cryptoTcb)
        }

        // Main Ground work area with top bar, editor Save/Discard toolbar, and Inspector overlay
        val inNoteEditor = state.destination == MobileDestination.Page
        Box(modifier = Modifier.weight(1f).fillMaxHeight().background(p.ground)) {
            Column(modifier = Modifier.fillMaxSize()) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(BrulionMobileMetrics.AppBarHeight)
                        .background(p.layer1)
                        .padding(horizontal = 16.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Column(modifier = Modifier.weight(1f)) {
                        val title = if (inNoteEditor) {
                            state.editorTitle.ifBlank { state.activePage?.title ?: BrulionMobileI18n.t(loc, "nav.note") }
                        } else {
                            BrulionMobileI18n.destinationLabel(loc, state.destination)
                        }
                        Text(title, color = p.ink, style = MaterialTheme.typography.titleLarge, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.semantics { heading() })
                        if (inNoteEditor && state.isCurrentPageDirty) {
                            Text(
                                BrulionMobileI18n.t(loc, "appbar.unsaved_edits"),
                                color = p.coralText,
                                style = MaterialTheme.typography.labelSmall,
                                modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
                            )
                        }
                    }
                    IconButton(
                        onClick = { controller.setInspectorOpen(!state.inspectorOpen) },
                        modifier = Modifier.defaultMinSize(
                            minWidth = BrulionMobileMetrics.MinTouchTarget,
                            minHeight = BrulionMobileMetrics.MinTouchTarget,
                        ),
                    ) {
                        Icon(
                            imageVector = Icons.Outlined.Info,
                            contentDescription = BrulionMobileI18n.t(loc, "appbar.inspector"),
                            tint = if (state.inspectorOpen) p.coralText else p.inkMuted,
                        )
                    }
                }
                Box(modifier = Modifier.weight(1f).fillMaxWidth()) {
                    ActiveDestinationContent(
                        controller = controller,
                        state = state,
                        bottomInsetPadding = if (inNoteEditor) 76.dp else 24.dp,
                    )
                }
            }

            if (inNoteEditor) {
                EditorBottomToolbar(
                    state = state,
                    onAddBlock = controller::addBlockAfterActive,
                    onToggleTask = { controller.toggleBlockTask(state.activeLineIdx) },
                    onDiscard = controller::discardCurrentEdits,
                    onSave = { controller.saveCurrentPage() },
                    modifier = Modifier
                        .align(Alignment.BottomCenter)
                        .imePadding(),
                )
            }

            if (state.inspectorOpen) {
                val closeInspLabel = BrulionMobileI18n.t(loc, "insp.close")
                Box(
                    modifier = Modifier
                        .fillMaxSize()
                        .background(p.scrimDrawer)
                        .testTag("inspector-backdrop")
                        .semantics {
                            contentDescription = closeInspLabel
                            role = Role.Button
                        }
                        .clickable(role = Role.Button, onClickLabel = closeInspLabel) { controller.setInspectorOpen(false) },
                ) {
                    PhoneInspectorDrawer(
                        controller = controller,
                        state = state,
                        modifier = Modifier
                            .align(Alignment.CenterEnd)
                            .fillMaxHeight()
                            .width(316.dp)
                            .testTag("phone-inspector-drawer")
                            .clickable(enabled = false) {},
                    )
                }
            }
        }
    }
}

@Composable
private fun PhoneAppBar(
    controller: BrulionMobileController,
    state: MobileUiState,
) {
    val p = LocalBrulionPalette.current
    val loc = state.locale
    val inNote = state.destination == MobileDestination.Page

    Row(
        modifier = Modifier
            .fillMaxWidth()
            .height(BrulionMobileMetrics.AppBarHeight)
            .background(p.layer1)
            .padding(horizontal = 6.dp)
            .testTag("phone-app-bar"),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        IconButton(
            onClick = {
                if (inNote) {
                    if (!controller.navigateBack()) controller.navigate(MobileDestination.Journal)
                } else {
                    controller.setDrawerOpen(true)
                }
            },
            modifier = Modifier.defaultMinSize(
                minWidth = BrulionMobileMetrics.ComfortableTouchTarget,
                minHeight = BrulionMobileMetrics.ComfortableTouchTarget,
            ),
        ) {
            Icon(
                imageVector = if (inNote) Icons.AutoMirrored.Outlined.ArrowBack else Icons.Outlined.Menu,
                contentDescription = if (inNote) BrulionMobileI18n.t(loc, "appbar.back") else BrulionMobileI18n.t(loc, "appbar.menu"),
                tint = p.ink,
            )
        }

        Column(modifier = Modifier.weight(1f).padding(horizontal = 4.dp)) {
            val title = when (state.destination) {
                MobileDestination.Page -> state.editorTitle.ifBlank { state.activePage?.title ?: BrulionMobileI18n.t(loc, "nav.note") }
                else -> BrulionMobileI18n.destinationLabel(loc, state.destination)
            }
            Text(
                text = title,
                color = p.ink,
                style = MaterialTheme.typography.titleLarge,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.semantics { heading() },
            )
            if (inNote && state.isCurrentPageDirty) {
                Text(
                    text = BrulionMobileI18n.t(loc, "appbar.unsaved_edits"),
                    color = p.coralText,
                    style = MaterialTheme.typography.labelSmall,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
                )
            }
        }

        if (state.nextReminderTime.isNotEmpty() && !inNote) {
            Surface(
                shape = CircleShape,
                color = p.amberTint,
                modifier = Modifier.padding(end = 4.dp),
            ) {
                Text(
                    text = state.nextReminderTime,
                    color = p.amber,
                    style = MaterialTheme.typography.labelSmall,
                    maxLines = 1,
                    softWrap = false,
                    modifier = Modifier.padding(horizontal = 9.dp, vertical = 4.dp),
                )
            }
        }

        IconButton(
            onClick = controller::toggleTheme,
            modifier = Modifier.defaultMinSize(
                minWidth = BrulionMobileMetrics.MinTouchTarget,
                minHeight = BrulionMobileMetrics.MinTouchTarget,
            ),
        ) {
            Icon(
                imageVector = if (state.darkTheme) Icons.Outlined.LightMode else Icons.Outlined.DarkMode,
                contentDescription = BrulionMobileI18n.t(loc, "appbar.switch_theme"),
                tint = p.inkMuted,
            )
        }

        IconButton(
            onClick = { controller.setInspectorOpen(true) },
            modifier = Modifier.defaultMinSize(
                minWidth = BrulionMobileMetrics.MinTouchTarget,
                minHeight = BrulionMobileMetrics.MinTouchTarget,
            ),
        ) {
            Icon(
                imageVector = Icons.Outlined.Info,
                contentDescription = BrulionMobileI18n.t(loc, "appbar.inspector"),
                tint = p.inkMuted,
            )
        }
    }
}

/**
 * Floating Pill Navigation Bar (`DESIGN.md` "Phone"):
 * 60 dp tall capsule on Layer 2 with Float shadow, Layer 4 active item capsule,
 * 4 canonical destinations (`Journal`, `Tasks`, `Search`, `Agents`), no "+" button.
 */
@Composable
private fun FloatingNavPill(
    locale: MobileLocale,
    current: MobileDestination,
    overdueCount: Int,
    onSelect: (MobileDestination) -> Unit,
    modifier: Modifier = Modifier,
) {
    val p = LocalBrulionPalette.current
    Surface(
        modifier = modifier
            .fillMaxWidth()
            .height(BrulionMobileMetrics.NavPillHeight)
            .shadow(elevation = 12.dp, shape = CircleShape)
            .testTag("floating-nav-pill"),
        shape = CircleShape,
        color = if (p.dark) p.layer2 else p.layer3,
    ) {
        Row(
            modifier = Modifier
                .fillMaxSize()
                .padding(horizontal = 6.dp, vertical = 5.dp),
            horizontalArrangement = Arrangement.spacedBy(4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            PhonePillDestinations.forEach { dest ->
                val selected = current == dest
                val bg = if (selected) p.layer4 else androidx.compose.ui.graphics.Color.Transparent
                val fg = if (selected) p.coralText else p.inkMuted
                val lbl = BrulionMobileI18n.destinationLabel(locale, dest)
                val pillDescription = when {
                    dest == MobileDestination.Tasks && overdueCount > 0 ->
                        "$lbl, ${BrulionMobileI18n.t(locale, "a11y.overdue_badge")}"
                    dest == MobileDestination.Agents ->
                        "$lbl, ${BrulionMobileI18n.t(locale, "a11y.new_agent_badge")}"
                    else -> lbl
                }
                Box(
                    modifier = Modifier
                        .weight(1f)
                        .fillMaxHeight()
                        .defaultMinSize(minHeight = BrulionMobileMetrics.MinTouchTarget)
                        .clip(CircleShape)
                        .background(bg)
                        .semantics(mergeDescendants = true) {
                            this.selected = selected
                            role = Role.Tab
                            contentDescription = pillDescription
                        }
                        .clickable(role = Role.Tab) { onSelect(dest) },
                    contentAlignment = Alignment.Center,
                ) {
                    Column(
                        horizontalAlignment = Alignment.CenterHorizontally,
                        verticalArrangement = Arrangement.Center,
                    ) {
                        Box {
                            Icon(
                                imageVector = iconForDestination(dest),
                                contentDescription = null,
                                tint = fg,
                                modifier = Modifier.size(20.dp),
                            )
                            if (dest == MobileDestination.Tasks && overdueCount > 0) {
                                Box(
                                    modifier = Modifier
                                        .align(Alignment.TopEnd)
                                        .size(7.dp)
                                        .clip(CircleShape)
                                        .background(p.crimson),
                                )
                            } else if (dest == MobileDestination.Agents) {
                                Box(
                                    modifier = Modifier
                                        .align(Alignment.TopEnd)
                                        .size(7.dp)
                                        .clip(CircleShape)
                                        .background(p.violet),
                                )
                            }
                        }
                        Spacer(Modifier.height(2.dp))
                        Text(
                            text = lbl,
                            color = fg,
                            style = MaterialTheme.typography.labelMedium,
                            maxLines = 1,
                            softWrap = false,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            }
        }
    }
}

/** Single-column flat menu-sheet Left Drawer (`docs/REDESIGN.md` "Drawer (phone)"). */
@Composable
private fun PhoneLeftDrawer(
    controller: BrulionMobileController,
    state: MobileUiState,
    modifier: Modifier = Modifier,
) {
    val p = LocalBrulionPalette.current
    val loc = state.locale
    Column(
        modifier = modifier
            .background(p.layer1)
            .padding(top = 14.dp),
    ) {
        // Notebook header + New Page action
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 16.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Row(
                modifier = Modifier.weight(1f),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Box(
                    modifier = Modifier
                        .size(32.dp)
                        .clip(RoundedCornerShape(9.dp))
                        .background(p.coral),
                    contentAlignment = Alignment.Center,
                ) {
                    Text("B", color = p.onCoral, fontWeight = FontWeight.Bold)
                }
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        state.vaultName,
                        color = p.ink,
                        style = MaterialTheme.typography.titleMedium,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        BrulionMobileI18n.tp(loc, "pages", state.pages.size),
                        color = p.inkFaint,
                        style = MaterialTheme.typography.labelSmall,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
            Surface(
                shape = RoundedCornerShape(BrulionMobileMetrics.RadiusMd),
                color = p.coral,
                modifier = Modifier
                    .defaultMinSize(minWidth = BrulionMobileMetrics.MinTouchTarget, minHeight = BrulionMobileMetrics.MinTouchTarget)
                    .clickable(role = Role.Button) { controller.createNewPage() },
            ) {
                Row(
                    modifier = Modifier.padding(horizontal = 10.dp, vertical = 10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    Icon(
                        Icons.Outlined.Add,
                        contentDescription = null,
                        tint = p.onCoral,
                        modifier = Modifier.size(16.dp),
                    )
                    Text(
                        BrulionMobileI18n.t(loc, "drawer.new"),
                        color = p.onCoral,
                        style = MaterialTheme.typography.labelMedium,
                        maxLines = 1,
                        softWrap = false,
                    )
                }
            }
        }

        Column(
            modifier = Modifier
                .weight(1f)
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 10.dp),
        ) {
            // Secondary places omitted from the 4-slot pill (48 dp flat menu-sheet rows)
            DrawerSecondaryDestinations.forEach { dest ->
                val selected = state.destination == dest
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .defaultMinSize(minHeight = BrulionMobileMetrics.ComfortableTouchTarget)
                        .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusSm))
                        .background(if (selected) p.layer3 else androidx.compose.ui.graphics.Color.Transparent)
                        .semantics {
                            this.selected = selected
                            role = Role.Tab
                        }
                        .clickable(role = Role.Tab) { controller.navigate(dest) }
                        .padding(horizontal = 12.dp, vertical = 10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(14.dp),
                ) {
                    Icon(
                        imageVector = iconForDestination(dest),
                        contentDescription = null,
                        tint = if (selected) p.coralText else p.inkMuted,
                        modifier = Modifier.size(21.dp),
                    )
                    Text(
                        text = BrulionMobileI18n.destinationLabel(loc, dest),
                        color = if (selected) p.coralText else p.ink,
                        style = MaterialTheme.typography.bodyMedium,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f),
                    )
                }
            }

            HorizontalDivider(
                color = p.borderSubtle,
                modifier = Modifier.padding(horizontal = 12.dp, vertical = 10.dp),
            )

            Text(
                text = BrulionMobileI18n.t(loc, "drawer.auxiliary"),
                color = p.inkMuted,
                style = MaterialTheme.typography.labelMedium,
                modifier = Modifier
                    .padding(horizontal = 12.dp, vertical = 6.dp)
                    .semantics { heading() },
            )

            MobileAuxiliaryView.entries.forEach { aux ->
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .defaultMinSize(minHeight = BrulionMobileMetrics.ComfortableTouchTarget)
                        .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusSm))
                        .clickable { controller.openAuxiliaryView(aux) }
                        .padding(horizontal = 12.dp, vertical = 10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    Icon(
                        imageVector = when (aux) {
                            MobileAuxiliaryView.DrawingBoard -> Icons.Outlined.Brush
                            MobileAuxiliaryView.LogsView -> Icons.Outlined.Info
                            MobileAuxiliaryView.ScanView -> Icons.Outlined.PictureAsPdf
                            else -> Icons.Outlined.Description
                        },
                        contentDescription = null,
                        tint = p.inkMuted,
                        modifier = Modifier.size(18.dp),
                    )
                    Text(
                        text = BrulionMobileI18n.auxiliaryViewLabel(loc, aux),
                        color = p.ink,
                        style = MaterialTheme.typography.bodyMedium,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f),
                    )
                }
            }

            HorizontalDivider(
                color = p.borderSubtle,
                modifier = Modifier.padding(horizontal = 12.dp, vertical = 10.dp),
            )

            Text(
                text = BrulionMobileI18n.t(loc, "drawer.pages"),
                color = p.inkMuted,
                style = MaterialTheme.typography.labelMedium,
                modifier = Modifier
                    .padding(horizontal = 12.dp, vertical = 6.dp)
                    .semantics { heading() },
            )

            state.pages.filter { !it.path.startsWith("journals/") }.forEach { pg ->
                val sel = state.destination == MobileDestination.Page && state.activePage?.path == pg.path
                val dirty = pg.path in state.dirtyPaths
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .defaultMinSize(minHeight = BrulionMobileMetrics.ComfortableTouchTarget)
                        .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusSm))
                        .background(if (sel) p.layer3 else androidx.compose.ui.graphics.Color.Transparent)
                        .clickable { controller.openPage(pg.path) }
                        .padding(horizontal = 12.dp, vertical = 10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    if (dirty) {
                        Box(Modifier.size(7.dp).clip(CircleShape).background(p.coral))
                    } else {
                        Icon(
                            Icons.Outlined.Description,
                            contentDescription = null,
                            tint = if (sel) p.coralText else p.inkMuted,
                            modifier = Modifier.size(18.dp),
                        )
                    }
                    Text(
                        text = pg.title,
                        color = p.ink,
                        style = MaterialTheme.typography.bodyMedium,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f),
                    )
                    if (pg.taskCount > 0) {
                        Text("${pg.taskCount}", color = p.inkMuted, style = MaterialTheme.typography.labelSmall)
                    }
                }
            }
        }

        // Fixed footer row: E2EE · Theme · Settings (`docs/REDESIGN.md` "Drawer (phone)")
        HorizontalDivider(color = p.borderSubtle)
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .background(p.layer0)
                .padding(horizontal = 8.dp, vertical = 8.dp),
            horizontalArrangement = Arrangement.SpaceEvenly,
        ) {
            DrawerFooterAction(
                icon = Icons.Outlined.Lock,
                label = if (state.cryptoTcb.bloodFailClosedVerified && state.cryptoTcb.rustFfiAvailable) {
                    BrulionMobileI18n.t(loc, "drawer.e2ee_ok")
                } else {
                    BrulionMobileI18n.t(loc, "drawer.e2ee_check")
                },
                tint = if (state.cryptoTcb.bloodFailClosedVerified) p.green else p.amber,
                onClick = controller::verifyCryptoTcb,
            )
            DrawerFooterAction(
                icon = if (state.darkTheme) Icons.Outlined.LightMode else Icons.Outlined.DarkMode,
                label = if (state.darkTheme) "Papier 2" else "Nocny 2",
                tint = p.inkMuted,
                onClick = controller::toggleTheme,
            )
            DrawerFooterAction(
                icon = Icons.Outlined.Settings,
                label = BrulionMobileI18n.t(loc, "nav.settings"),
                tint = p.inkMuted,
                onClick = { controller.navigate(MobileDestination.Settings) },
            )
        }
    }
}

@Composable
private fun DrawerFooterAction(
    icon: ImageVector,
    label: String,
    tint: androidx.compose.ui.graphics.Color,
    onClick: () -> Unit,
) {
    val p = LocalBrulionPalette.current
    Column(
        modifier = Modifier
            .defaultMinSize(minWidth = 68.dp, minHeight = BrulionMobileMetrics.ComfortableTouchTarget)
            .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusSm))
            .semantics(mergeDescendants = true) {
                role = Role.Button
                contentDescription = label
            }
            .clickable(role = Role.Button, onClick = onClick)
            .padding(horizontal = 6.dp, vertical = 6.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(3.dp),
    ) {
        Icon(icon, contentDescription = null, tint = tint, modifier = Modifier.size(19.dp))
        Text(
            label,
            color = p.inkMuted,
            style = MaterialTheme.typography.labelSmall,
            maxLines = 1,
            softWrap = false,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

@Composable
private fun PhoneInspectorDrawer(
    controller: BrulionMobileController,
    state: MobileUiState,
    modifier: Modifier = Modifier,
) {
    val p = LocalBrulionPalette.current
    val loc = state.locale
    Column(
        modifier = modifier
            .background(p.layer2)
            .padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Text(
                BrulionMobileI18n.t(loc, "insp.title"),
                color = p.ink,
                style = MaterialTheme.typography.titleMedium,
                modifier = Modifier.semantics { heading() },
            )
            IconButton(
                onClick = { controller.setInspectorOpen(false) },
                modifier = Modifier.defaultMinSize(
                    minWidth = BrulionMobileMetrics.MinTouchTarget,
                    minHeight = BrulionMobileMetrics.MinTouchTarget,
                ),
            ) {
                Icon(
                    Icons.Outlined.Close,
                    contentDescription = BrulionMobileI18n.t(loc, "insp.close"),
                    tint = p.inkMuted,
                )
            }
        }

        // Segmented control: Outline · Links · Day
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
                .background(p.layer1)
                .padding(3.dp),
            horizontalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            MobileInspectorTab.entries.forEach { tab ->
                val sel = state.inspectorTab == tab
                Box(
                    modifier = Modifier
                        .weight(1f)
                        .defaultMinSize(minHeight = BrulionMobileMetrics.MinTouchTarget)
                        .clip(RoundedCornerShape(7.dp))
                        .background(if (sel) p.layer4 else androidx.compose.ui.graphics.Color.Transparent)
                        .semantics {
                            selected = sel
                            role = Role.Tab
                        }
                        .clickable(role = Role.Tab) { controller.setInspectorTab(tab) },
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        BrulionMobileI18n.inspectorTabLabel(loc, tab),
                        color = if (sel) p.ink else p.inkMuted,
                        style = MaterialTheme.typography.labelMedium,
                        maxLines = 1,
                        softWrap = false,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }

        Column(
            modifier = Modifier.weight(1f).verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            when (state.inspectorTab) {
                MobileInspectorTab.Outline -> {
                    Text(BrulionMobileI18n.t(loc, "insp.headings"), color = p.inkMuted, style = MaterialTheme.typography.labelMedium)
                    if (state.activeOutline.isEmpty()) {
                        Text(BrulionMobileI18n.t(loc, "insp.open_page_headings"), color = p.inkMuted, style = MaterialTheme.typography.bodyMedium)
                    } else {
                        state.activeOutline.forEach { h ->
                            val targetIdx = (h.line - 2).coerceAtLeast(0)
                            Box(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .defaultMinSize(minHeight = BrulionMobileMetrics.MinTouchTarget)
                                    .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusSm))
                                    .background(p.layer3)
                                    .clickable {
                                        controller.selectBlock(targetIdx)
                                        controller.setInspectorOpen(false)
                                    }
                                    .padding(start = (10 + (h.level - 1) * 12).dp, end = 10.dp, top = 8.dp, bottom = 8.dp),
                                contentAlignment = Alignment.CenterStart,
                            ) {
                                Text(
                                    text = h.text,
                                    color = p.ink,
                                    style = MaterialTheme.typography.bodyMedium,
                                )
                            }
                        }
                    }
                }
                MobileInspectorTab.Links -> {
                    Text(
                        "${BrulionMobileI18n.t(loc, "insp.backlinks")} (${state.activeBacklinks.size})",
                        color = p.inkMuted,
                        style = MaterialTheme.typography.labelMedium,
                    )
                    if (state.activeBacklinks.isEmpty()) {
                        Text(BrulionMobileI18n.t(loc, "insp.no_backlinks"), color = p.inkFaint, style = MaterialTheme.typography.bodyMedium)
                    } else {
                        state.activeBacklinks.forEach { bl ->
                            Box(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .defaultMinSize(minHeight = BrulionMobileMetrics.MinTouchTarget)
                                    .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusSm))
                                    .background(p.layer3)
                                    .clickable { controller.openPage(bl) }
                                    .padding(horizontal = 10.dp, vertical = 8.dp),
                                contentAlignment = Alignment.CenterStart,
                            ) {
                                Text(
                                    text = bl.substringAfterLast('/').removeSuffix(".md"),
                                    color = p.linkBlue,
                                    style = MaterialTheme.typography.bodyMedium,
                                )
                            }
                        }
                    }
                    Spacer(Modifier.height(4.dp))
                    Text(
                        "${BrulionMobileI18n.t(loc, "insp.outgoing")} (${state.activeForwardLinks.size})",
                        color = p.inkMuted,
                        style = MaterialTheme.typography.labelMedium,
                    )
                    if (state.activeForwardLinks.isEmpty()) {
                        Text(BrulionMobileI18n.t(loc, "insp.no_outgoing"), color = p.inkFaint, style = MaterialTheme.typography.bodyMedium)
                    } else {
                        state.activeForwardLinks.forEach { fl ->
                            Box(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .defaultMinSize(minHeight = BrulionMobileMetrics.MinTouchTarget)
                                    .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusSm))
                                    .background(p.layer3)
                                    .clickable { controller.openPage(fl) }
                                    .padding(horizontal = 10.dp, vertical = 8.dp),
                                contentAlignment = Alignment.CenterStart,
                            ) {
                                Text(
                                    text = fl.substringAfterLast('/').removeSuffix(".md"),
                                    color = p.linkBlue,
                                    style = MaterialTheme.typography.bodyMedium,
                                )
                            }
                        }
                    }
                }
                MobileInspectorTab.Day -> {
                    Text(
                        "${BrulionMobileI18n.t(loc, "insp.open_tasks")} (${state.openTaskCount})",
                        color = p.inkMuted,
                        style = MaterialTheme.typography.labelMedium,
                    )
                    state.tasks.filter { !it.done }.take(6).forEach { task ->
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .clip(RoundedCornerShape(8.dp))
                                .background(p.layer3)
                                .clickable { controller.toggleTaskRow(task.path, task.lineIdx) }
                                .padding(10.dp),
                            verticalArrangement = Arrangement.spacedBy(4.dp),
                        ) {
                            Text(task.text, color = p.ink, style = MaterialTheme.typography.bodyMedium)
                            if (task.overdue) {
                                Text(
                                    "${task.due} · ${BrulionMobileI18n.t(loc, "tasks.overdue_chip")}",
                                    color = p.crimsonText,
                                    style = MaterialTheme.typography.labelSmall,
                                )
                            } else if (task.hasReminder) {
                                Text(
                                    "${BrulionMobileI18n.t(loc, "insp.reminder_prefix")} ${task.reminderTime}",
                                    color = p.amber,
                                    style = MaterialTheme.typography.labelSmall,
                                )
                            }
                        }
                    }
                }
            }
        }

        CryptoTcbCompactPill(locale = loc, report = state.cryptoTcb)
    }
}

@Composable
private fun ActiveDestinationContent(
    controller: BrulionMobileController,
    state: MobileUiState,
    bottomInsetPadding: androidx.compose.ui.unit.Dp,
) {
    when (state.destination) {
        MobileDestination.Journal -> JournalStreamScreen(
            state = state,
            bottomInsetPadding = bottomInsetPadding,
            onOpenPage = controller::openPage,
            onToggleTask = controller::toggleTaskRow,
            onCaptureChange = controller::updateCaptureInput,
            onCaptureSubmit = controller::submitCapture,
        )
        MobileDestination.Page -> NoteEditorScreen(
            state = state,
            bottomInsetPadding = bottomInsetPadding,
            onEditTitle = controller::editTitle,
            onSelectBlock = controller::selectBlock,
            onEditActiveBlock = controller::editActiveBlock,
            onToggleBlockTask = controller::toggleBlockTask,
            onToggleSourceMode = controller::toggleEditorSourceMode,
            onEditSource = controller::editSourceMarkdown,
            onToggleFold = controller::toggleBlockFold,
            onIndentBlock = controller::indentBlock,
            onOutdentBlock = controller::outdentBlock,
            onMoveBlockUp = { controller.moveBlockUp(it) },
            onMoveBlockDown = { controller.moveBlockDown(it) },
            onDeleteBlock = { controller.deleteBlock(it) },
            onOpenWikilink = { controller.openWikilink(it) },
            onOpenTag = controller::openTagSearch,
            onEncryptionPasswordChange = controller::updateEncryptionPasswordInput,
            onUnlockEncryptedNote = { controller.unlockActiveNote() },
        )
        MobileDestination.AllPages -> AllPagesScreen(
            state = state,
            bottomInsetPadding = bottomInsetPadding,
            onFilterChange = controller::updatePageFilter,
            onOpenPage = controller::openPage,
            onCreateNew = controller::createNewPage,
        )
        MobileDestination.Tasks -> TasksScreen(
            state = state,
            bottomInsetPadding = bottomInsetPadding,
            onToggleTask = controller::toggleTaskRow,
            onToggleShowCompleted = controller::toggleShowCompletedTasks,
        )
        MobileDestination.Search -> SearchScreen(
            state = state,
            bottomInsetPadding = bottomInsetPadding,
            onQueryChange = controller::updateSearchQuery,
            onOpenPage = controller::openPage,
        )
        MobileDestination.Settings -> FullSettingsScreen(
            controller = controller,
            state = state,
            bottomInsetPadding = bottomInsetPadding,
        )
        MobileDestination.Agents,
        MobileDestination.Tags,
        MobileDestination.Calendar,
        MobileDestination.Graph,
        -> SecondaryDestinationOverview(
            destination = state.destination,
            controller = controller,
            state = state,
            bottomInsetPadding = bottomInsetPadding,
            onOpenPage = controller::openPage,
        )
        else -> CanonicalDomainDestinationView(
            destination = state.destination,
            controller = controller,
            state = state,
            bottomInsetPadding = bottomInsetPadding,
        )
    }
}

/** Thin phone Nocny 2 Live Margin indicator (`DESIGN.md` "The margin": ticks 10 dp from edge). */
@Composable
private fun PhoneMarginTick(tick: MarginTickKind) {
    val p = LocalBrulionPalette.current
    Box(
        modifier = Modifier.width(14.dp).padding(top = 8.dp),
        contentAlignment = Alignment.Center,
    ) {
        when (tick) {
            MarginTickKind.Edit -> Box(
                modifier = Modifier
                    .size(9.dp)
                    .clip(CircleShape)
                    .background(p.coral)
                    .border(1.5.dp, p.ground, CircleShape),
            )
            MarginTickKind.Reminder -> Box(
                modifier = Modifier
                    .width(10.dp)
                    .height(3.dp)
                    .clip(RoundedCornerShape(2.dp))
                    .background(p.amber),
            )
            MarginTickKind.Overdue -> Box(
                modifier = Modifier
                    .width(10.dp)
                    .height(3.dp)
                    .clip(RoundedCornerShape(2.dp))
                    .background(p.crimson),
            )
            MarginTickKind.Agent -> Box(
                modifier = Modifier
                    .width(10.dp)
                    .height(3.dp)
                    .clip(RoundedCornerShape(2.dp))
                    .background(p.violet),
            )
            MarginTickKind.Conflict -> Box(
                modifier = Modifier
                    .width(10.dp)
                    .height(3.dp)
                    .clip(RoundedCornerShape(2.dp))
                    .background(p.linkBlue),
            )
            MarginTickKind.None -> Spacer(Modifier.size(1.dp))
        }
    }
}

@Composable
private fun JournalStreamScreen(
    state: MobileUiState,
    bottomInsetPadding: androidx.compose.ui.unit.Dp,
    onOpenPage: (String) -> Unit,
    onToggleTask: (String, Int) -> Unit,
    onCaptureChange: (String) -> Unit,
    onCaptureSubmit: () -> Unit,
) {
    val p = LocalBrulionPalette.current
    val loc = state.locale
    LazyColumn(
        modifier = Modifier
            .fillMaxSize()
            .background(p.ground)
            .testTag("journal-view"),
        contentPadding = PaddingValues(start = 10.dp, end = 20.dp, top = 16.dp, bottom = bottomInsetPadding),
        verticalArrangement = Arrangement.spacedBy(18.dp),
    ) {
        // Stream meta header + quick capture bar
        item {
            Column(
                modifier = Modifier.padding(start = 16.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        "${BrulionMobileI18n.tp(loc, "days_with_notes", state.journalDays.size)} · ${BrulionMobileI18n.tp(loc, "open_tasks", state.openTaskCount)}",
                        color = p.inkMuted,
                        style = MaterialTheme.typography.labelMedium,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f),
                    )
                    if (state.cryptoTcb.bloodFailClosedVerified && state.cryptoTcb.rustFfiAvailable) {
                        Surface(shape = CircleShape, color = p.greenTint) {
                            Text(
                                "E2EE",
                                color = p.green,
                                style = MaterialTheme.typography.labelSmall,
                                maxLines = 1,
                                softWrap = false,
                                modifier = Modifier.padding(horizontal = 8.dp, vertical = 2.dp),
                            )
                        }
                    }
                }

                // Inline quick capture row
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
                        .background(p.layer2)
                        .padding(start = 12.dp, end = 6.dp, top = 4.dp, bottom = 4.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    val captureLabel = BrulionMobileI18n.t(loc, "journal.capture_placeholder")
                    BasicTextField(
                        value = state.captureInput,
                        onValueChange = onCaptureChange,
                        textStyle = MaterialTheme.typography.bodyMedium.copy(color = p.ink),
                        cursorBrush = SolidColor(p.coral),
                        singleLine = true,
                        modifier = Modifier
                            .weight(1f)
                            .testTag("journal-capture-input")
                            .semantics { contentDescription = captureLabel },
                        decorationBox = { inner ->
                            if (state.captureInput.isEmpty()) {
                                Text(
                                    captureLabel,
                                    color = p.inkFaint,
                                    style = MaterialTheme.typography.bodyMedium,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                            inner()
                        },
                    )
                    Surface(
                        shape = RoundedCornerShape(BrulionMobileMetrics.RadiusSm),
                        color = p.coral,
                        modifier = Modifier
                            .defaultMinSize(minWidth = BrulionMobileMetrics.MinTouchTarget, minHeight = BrulionMobileMetrics.MinTouchTarget)
                            .testTag("journal-capture-submit")
                            .clickable(role = Role.Button, onClick = onCaptureSubmit),
                    ) {
                        Box(Modifier.padding(horizontal = 12.dp), contentAlignment = Alignment.Center) {
                            Text(
                                BrulionMobileI18n.t(loc, "journal.add"),
                                color = p.onCoral,
                                style = MaterialTheme.typography.labelMedium,
                                maxLines = 1,
                                softWrap = false,
                            )
                        }
                    }
                }
            }
        }

        itemsIndexed(state.journalDays) { idx, day ->
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                if (idx > 0) {
                    HorizontalDivider(
                        color = p.borderSubtle,
                        modifier = Modifier.padding(start = 16.dp, top = 4.dp, bottom = 8.dp),
                    )
                }

                // Phone day heading (`docs/REDESIGN.md`: eyebrow + date + badge + open icon)
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(start = 16.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Column(
                        modifier = Modifier
                            .weight(1f)
                            .clickable { onOpenPage(day.path) },
                        verticalArrangement = Arrangement.spacedBy(2.dp),
                    ) {
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            Text(
                                day.eyebrow,
                                color = p.inkMuted,
                                style = MaterialTheme.typography.labelMedium,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            if (day.badge.isNotEmpty()) {
                                Surface(
                                    shape = CircleShape,
                                    color = if (day.isToday) p.coral else p.layer3,
                                ) {
                                    Text(
                                        day.badge,
                                        color = if (day.isToday) p.onCoral else p.inkMuted,
                                        style = MaterialTheme.typography.labelSmall,
                                        maxLines = 1,
                                        softWrap = false,
                                        modifier = Modifier.padding(horizontal = 8.dp, vertical = 2.dp),
                                    )
                                }
                            }
                        }
                        Text(
                            day.heading,
                            color = p.ink,
                            style = MaterialTheme.typography.headlineSmall,
                            modifier = Modifier.semantics { heading() },
                        )
                    }
                    Surface(
                        shape = RoundedCornerShape(BrulionMobileMetrics.RadiusSm),
                        color = p.layer2,
                        modifier = Modifier
                            .defaultMinSize(minHeight = BrulionMobileMetrics.MinTouchTarget)
                            .clickable(role = Role.Button) { onOpenPage(day.path) },
                    ) {
                        Box(
                            modifier = Modifier.padding(horizontal = 12.dp),
                            contentAlignment = Alignment.Center,
                        ) {
                            Text(
                                BrulionMobileI18n.t(loc, "journal.edit"),
                                color = p.inkMuted,
                                style = MaterialTheme.typography.labelMedium,
                                maxLines = 1,
                                softWrap = false,
                            )
                        }
                    }
                }

                // Journal blocks with thin phone Nocny 2 margin
                day.blocks.forEach { blk ->
                    val blockModifier = if (blk.isTask) {
                        val taskState = if (blk.taskDone) ToggleableState.On else ToggleableState.Off
                        val taskStateLabel = BrulionMobileI18n.t(loc, if (blk.taskDone) "a11y.task_done" else "a11y.task_open")
                        Modifier
                            .fillMaxWidth()
                            .defaultMinSize(minHeight = 40.dp)
                            .semantics(mergeDescendants = true) {
                                role = Role.Checkbox
                                toggleableState = taskState
                                stateDescription = taskStateLabel
                            }
                            .clickable(role = Role.Checkbox) { onToggleTask(day.path, blk.lineIdx) }
                            .padding(vertical = 4.dp)
                    } else {
                        Modifier
                            .fillMaxWidth()
                            .defaultMinSize(minHeight = 40.dp)
                            .clickable(role = Role.Button) { onOpenPage(day.path) }
                            .padding(vertical = 4.dp)
                    }
                    Row(
                        modifier = blockModifier,
                        verticalAlignment = Alignment.Top,
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        PhoneMarginTick(blk.tick)
                        Row(
                            modifier = Modifier.weight(1f),
                            verticalAlignment = Alignment.Top,
                            horizontalArrangement = Arrangement.spacedBy(10.dp),
                        ) {
                            if (blk.isTask) {
                                Box(
                                    modifier = Modifier
                                        .padding(top = 5.dp)
                                        .size(18.dp)
                                        .clip(RoundedCornerShape(5.dp))
                                        .background(if (blk.taskDone) p.greenTint else androidx.compose.ui.graphics.Color.Transparent)
                                        .border(1.5.dp, if (blk.taskDone) p.green else p.inkMuted, RoundedCornerShape(5.dp)),
                                    contentAlignment = Alignment.Center,
                                ) {
                                    if (blk.taskDone) {
                                        Icon(Icons.Outlined.Check, contentDescription = null, tint = p.green, modifier = Modifier.size(13.dp))
                                    }
                                }
                            } else {
                                Box(
                                    modifier = Modifier
                                        .padding(top = 11.dp)
                                        .size(5.dp)
                                        .clip(CircleShape)
                                        .background(p.inkMuted),
                                )
                            }
                            Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                                Text(
                                    text = blk.displayText,
                                    color = if (blk.taskDone) p.inkMuted else p.ink,
                                    style = MaterialTheme.typography.bodyLarge,
                                )
                                if (blk.tick == MarginTickKind.Reminder || blk.tick == MarginTickKind.Overdue || blk.tick == MarginTickKind.Agent) {
                                    val (bg, fg) = when (blk.tick) {
                                        MarginTickKind.Reminder -> p.amberTint to p.amber
                                        MarginTickKind.Overdue -> p.crimsonTint to p.crimsonText
                                        else -> p.violetTint to p.violet
                                    }
                                    Surface(shape = CircleShape, color = bg) {
                                        Text(
                                            text = BrulionMobileI18n.tickLabel(loc, blk.tick, blk.tickLabel),
                                            color = fg,
                                            style = MaterialTheme.typography.labelSmall,
                                            maxLines = 1,
                                            softWrap = false,
                                            modifier = Modifier.padding(horizontal = 8.dp, vertical = 2.dp),
                                        )
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun buildInlineMarkdownAnnotatedString(
    text: String,
    p: BrulionPalette,
    fonts: BrulionFontFamilies,
    onOpenWikilink: (String) -> Unit,
    onOpenTag: (String) -> Unit,
): AnnotatedString {
    val spans = BrulionInlineParser.parse(text)
    return buildAnnotatedString {
        for (span in spans) {
            when (span) {
                is BrulionInlineSpan.Text -> append(span.text)
                is BrulionInlineSpan.Bold -> withStyle(SpanStyle(fontWeight = FontWeight.Bold, color = p.ink)) {
                    append(span.text)
                }
                is BrulionInlineSpan.Italic -> withStyle(SpanStyle(fontStyle = FontStyle.Italic, color = p.ink)) {
                    append(span.text)
                }
                is BrulionInlineSpan.Code -> withStyle(
                    SpanStyle(
                        fontFamily = fonts.mono,
                        background = p.layer3,
                        color = p.coralText,
                    ),
                ) {
                    append(span.code)
                }
                is BrulionInlineSpan.Wikilink -> withLink(
                    LinkAnnotation.Clickable(
                        tag = "wikilink:${span.target}",
                        styles = TextLinkStyles(
                            style = SpanStyle(
                                color = p.linkBlue,
                                textDecoration = TextDecoration.Underline,
                                fontWeight = FontWeight.Medium,
                            ),
                        ),
                        linkInteractionListener = { onOpenWikilink(span.target) },
                    ),
                ) {
                    append(span.display)
                }
                is BrulionInlineSpan.Tag -> withLink(
                    LinkAnnotation.Clickable(
                        tag = "tag:${span.tag}",
                        styles = TextLinkStyles(
                            style = SpanStyle(
                                color = p.violet,
                                background = p.violetTint,
                                fontWeight = FontWeight.Medium,
                            ),
                        ),
                        linkInteractionListener = { onOpenTag(span.tag) },
                    ),
                ) {
                    append(span.raw)
                }
                is BrulionInlineSpan.Link -> if (BrulionInlineParser.isSafeExternalUrl(span.url)) {
                    withLink(
                        LinkAnnotation.Url(
                            url = span.url,
                            styles = TextLinkStyles(
                                style = SpanStyle(
                                    color = p.linkBlue,
                                    textDecoration = TextDecoration.Underline,
                                ),
                            ),
                        ),
                    ) {
                        append(span.label)
                    }
                } else {
                    append(span.raw)
                }
                is BrulionInlineSpan.BlockRef -> withStyle(
                    SpanStyle(
                        fontFamily = fonts.mono,
                        color = p.amber,
                        background = p.amberTint,
                    ),
                ) {
                    append(span.raw)
                }
                is BrulionInlineSpan.BlockId -> withStyle(
                    SpanStyle(
                        fontFamily = fonts.mono,
                        color = p.inkFaint,
                    ),
                ) {
                    append(span.raw)
                }
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun NoteEditorScreen(
    state: MobileUiState,
    bottomInsetPadding: androidx.compose.ui.unit.Dp,
    onEditTitle: (String) -> Unit,
    onSelectBlock: (Int) -> Unit,
    onEditActiveBlock: (String) -> Unit,
    onToggleBlockTask: (Int) -> Unit,
    onToggleSourceMode: () -> Unit = {},
    onEditSource: (String) -> Unit = {},
    onToggleFold: (Int) -> Unit = {},
    onIndentBlock: (Int) -> Unit = {},
    onOutdentBlock: (Int) -> Unit = {},
    onMoveBlockUp: (Int) -> Unit = {},
    onMoveBlockDown: (Int) -> Unit = {},
    onDeleteBlock: (Int) -> Unit = {},
    onOpenWikilink: (String) -> Unit = {},
    onOpenTag: (String) -> Unit = {},
    onEncryptionPasswordChange: (String) -> Unit = {},
    onUnlockEncryptedNote: () -> Unit = {},
) {
    val p = LocalBrulionPalette.current
    val fonts = LocalBrulionFonts.current
    val loc = state.locale
    val page = state.activePage
    if (page == null) {
        Box(
            Modifier
                .fillMaxSize()
                .testTag("page-mobile-top-row"),
            contentAlignment = Alignment.Center,
        ) {
            Text(BrulionMobileI18n.t(loc, "editor.no_note"), color = p.inkMuted)
        }
        return
    }
    val isLockedEncrypted = state.activeNoteEncrypted && !state.activeNoteUnlocked
    val parsedBlocks = BrulionMarkdownCodec.parseLines(state.editorLines)
    val hiddenLines = BrulionMarkdownCodec.hiddenLineIndices(parsedBlocks, state.editorFoldedLines)
    val visibleBlocks = parsedBlocks.filter { blk ->
        blk.kind == OutlinerBlockKind.Frontmatter || blk.startLineIdx !in hiddenLines
    }
    val fmRange = BrulionMarkdownCodec.frontmatterLineRange(state.editorLines)

    LazyColumn(
        modifier = Modifier
            .fillMaxSize()
            .background(p.ground)
            .testTag("page-mobile-top-row"),
        contentPadding = PaddingValues(start = 10.dp, end = 20.dp, top = 14.dp, bottom = bottomInsetPadding),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        item {
            Column(
                modifier = Modifier.padding(start = 16.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        page.path,
                        color = p.inkFaint,
                        style = MaterialTheme.typography.labelSmall,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f),
                    )
                    Spacer(Modifier.width(8.dp))
                    Text(
                        "${BrulionMobileI18n.tp(loc, "links", page.linkCount)} · ${BrulionMobileI18n.tp(loc, "tasks", page.taskCount)}",
                        color = p.inkMuted,
                        style = MaterialTheme.typography.labelSmall,
                        maxLines = 1,
                        softWrap = false,
                    )
                }

                // Inline title (`DESIGN.md` "Inline title": no boxed field, subtle bottom rule)
                Column {
                    val titleLabel = BrulionMobileI18n.t(loc, "a11y.note_title_field")
                    BasicTextField(
                        value = state.editorTitle,
                        onValueChange = onEditTitle,
                        readOnly = isLockedEncrypted,
                        textStyle = MaterialTheme.typography.headlineMedium.copy(color = p.ink),
                        cursorBrush = SolidColor(p.coral),
                        maxLines = 2,
                        modifier = Modifier
                            .fillMaxWidth()
                            .testTag("editor-title-input")
                            .semantics { contentDescription = titleLabel },
                    )
                    Spacer(Modifier.height(6.dp))
                    Box(
                        modifier = Modifier
                            .fillMaxWidth()
                            .height(if (state.isCurrentPageDirty) 1.5.dp else 1.dp)
                            .background(if (state.isCurrentPageDirty) p.coral else p.borderSubtle),
                    )
                }

                // Clickable tag pills (Agent Violet)
                if (page.tags.isNotEmpty()) {
                    FlowRow(
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        page.tags.take(6).forEach { tag ->
                            Surface(
                                shape = CircleShape,
                                color = p.violetTint,
                                modifier = Modifier
                                    .clickable(role = Role.Button) { onOpenTag(tag) },
                            ) {
                                Text(
                                    "#$tag",
                                    color = p.violet,
                                    style = MaterialTheme.typography.labelMedium,
                                    maxLines = 1,
                                    softWrap = false,
                                    modifier = Modifier.padding(horizontal = 9.dp, vertical = 3.dp),
                                )
                            }
                        }
                    }
                }

                // Outliner / Source mode toggle + active block quick controls
                if (!isLockedEncrypted) {
                    FlowRow(
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Surface(
                            shape = RoundedCornerShape(BrulionMobileMetrics.RadiusSm),
                            color = if (!state.editorSourceMode) p.coralTint else p.layer3,
                            modifier = Modifier
                                .defaultMinSize(minHeight = BrulionMobileMetrics.MinTouchTarget)
                                .testTag("editor-mode-outliner-btn")
                                .semantics {
                                    role = Role.Tab
                                    selected = !state.editorSourceMode
                                }
                                .clickable(role = Role.Tab) { if (state.editorSourceMode) onToggleSourceMode() },
                        ) {
                            Box(Modifier.padding(horizontal = 12.dp), contentAlignment = Alignment.Center) {
                                Text(
                                    BrulionMobileI18n.t(loc, "editor.mode_outliner"),
                                    color = if (!state.editorSourceMode) p.coralText else p.inkMuted,
                                    style = MaterialTheme.typography.labelMedium,
                                    maxLines = 1,
                                    softWrap = false,
                                )
                            }
                        }
                        Surface(
                            shape = RoundedCornerShape(BrulionMobileMetrics.RadiusSm),
                            color = if (state.editorSourceMode) p.coralTint else p.layer3,
                            modifier = Modifier
                                .defaultMinSize(minHeight = BrulionMobileMetrics.MinTouchTarget)
                                .testTag("editor-mode-source-btn")
                                .semantics {
                                    role = Role.Tab
                                    selected = state.editorSourceMode
                                }
                                .clickable(role = Role.Tab) { if (!state.editorSourceMode) onToggleSourceMode() },
                        ) {
                            Box(Modifier.padding(horizontal = 12.dp), contentAlignment = Alignment.Center) {
                                Text(
                                    BrulionMobileI18n.t(loc, "editor.mode_source"),
                                    color = if (state.editorSourceMode) p.coralText else p.inkMuted,
                                    style = MaterialTheme.typography.labelMedium,
                                    maxLines = 1,
                                    softWrap = false,
                                )
                            }
                        }
                    }

                    if (state.editorNotice.isNotBlank()) {
                        Text(
                            text = state.editorNotice,
                            color = p.amber,
                            style = MaterialTheme.typography.labelSmall,
                            modifier = Modifier
                                .testTag("editor-notice-banner")
                                .semantics { liveRegion = LiveRegionMode.Polite },
                        )
                    }
                }
            }
        }

        if (isLockedEncrypted) {
            item {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(start = 16.dp, top = 8.dp)
                        .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusLg))
                        .background(p.layer2)
                        .border(1.dp, p.borderStrong, RoundedCornerShape(BrulionMobileMetrics.RadiusLg))
                        .padding(16.dp)
                        .testTag("encrypted-note-unlock-card"),
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Icon(
                            imageVector = Icons.Outlined.Lock,
                            contentDescription = null,
                            tint = p.amber,
                            modifier = Modifier.size(20.dp),
                        )
                        Text(
                            text = BrulionMobileI18n.t(loc, "e2ee.state_encrypted_locked"),
                            color = p.ink,
                            style = MaterialTheme.typography.titleMedium,
                            modifier = Modifier.semantics { heading() },
                        )
                    }
                    Text(
                        text = BrulionMobileI18n.t(loc, "e2ee.locked_body"),
                        color = p.inkMuted,
                        style = MaterialTheme.typography.bodyMedium,
                        modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
                    )
                    if (state.activeNoteEncryptionHint.isNotBlank()) {
                        Text(
                            text = "${BrulionMobileI18n.t(loc, "lock.hint_prefix")}: ${state.activeNoteEncryptionHint}",
                            color = p.inkFaint,
                            style = MaterialTheme.typography.labelMedium,
                        )
                    }
                    val pwLabel = BrulionMobileI18n.t(loc, "e2ee.password_placeholder")
                    Box(
                        modifier = Modifier
                            .fillMaxWidth()
                            .defaultMinSize(minHeight = BrulionMobileMetrics.ComfortableTouchTarget)
                            .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
                            .background(p.layer3)
                            .border(
                                1.dp,
                                if (state.encryptionError.isNotEmpty()) p.crimson else p.borderStrong,
                                RoundedCornerShape(BrulionMobileMetrics.RadiusMd),
                            )
                            .padding(horizontal = 12.dp, vertical = 10.dp),
                        contentAlignment = Alignment.CenterStart,
                    ) {
                        if (state.encryptionPasswordInput.isEmpty()) {
                            Text(pwLabel, color = p.inkFaint, style = MaterialTheme.typography.bodyMedium)
                        }
                        BasicTextField(
                            value = state.encryptionPasswordInput,
                            onValueChange = onEncryptionPasswordChange,
                            singleLine = true,
                            visualTransformation = PasswordVisualTransformation(),
                            textStyle = MaterialTheme.typography.bodyMedium.copy(color = p.ink),
                            cursorBrush = SolidColor(p.coral),
                            modifier = Modifier
                                .fillMaxWidth()
                                .testTag("encrypted-note-unlock-password")
                                .semantics {
                                    password()
                                    contentDescription = pwLabel
                                },
                        )
                    }
                    if (state.encryptionError.isNotEmpty()) {
                        Text(
                            text = state.encryptionError,
                            color = p.crimsonText,
                            style = MaterialTheme.typography.labelSmall,
                            modifier = Modifier
                                .testTag("encrypted-note-unlock-error")
                                .semantics { liveRegion = LiveRegionMode.Assertive },
                        )
                    }
                    Surface(
                        shape = RoundedCornerShape(BrulionMobileMetrics.RadiusMd),
                        color = p.coral,
                        modifier = Modifier
                            .fillMaxWidth()
                            .defaultMinSize(minHeight = BrulionMobileMetrics.ComfortableTouchTarget)
                            .testTag("encrypted-note-unlock-button")
                            .clickable(role = Role.Button, onClick = onUnlockEncryptedNote),
                    ) {
                        Box(contentAlignment = Alignment.Center, modifier = Modifier.padding(horizontal = 16.dp, vertical = 10.dp)) {
                            Text(
                                text = BrulionMobileI18n.t(loc, "e2ee.unlock_note"),
                                color = p.onCoral,
                                style = MaterialTheme.typography.labelLarge,
                                maxLines = 1,
                                softWrap = false,
                            )
                        }
                    }
                }
            }
        } else if (state.editorSourceMode) {
            item {
                val sourceText = state.editorLines.joinToString("\n")
                val srcLabel = BrulionMobileI18n.t(loc, "editor.mode_source")
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(start = 16.dp)
                        .defaultMinSize(minHeight = 260.dp)
                        .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
                        .background(p.layer2)
                        .border(1.dp, p.border, RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
                        .padding(14.dp),
                ) {
                    BasicTextField(
                        value = sourceText,
                        onValueChange = onEditSource,
                        textStyle = MaterialTheme.typography.bodyMedium.copy(
                            color = p.ink,
                            fontFamily = fonts.mono,
                        ),
                        cursorBrush = SolidColor(p.coral),
                        modifier = Modifier
                            .fillMaxWidth()
                            .defaultMinSize(minHeight = 232.dp)
                            .testTag("editor-source-input")
                            .semantics { contentDescription = srcLabel },
                    )
                }
            }
        } else {
            itemsIndexed(
                items = visibleBlocks,
                key = { _, blk -> "${blk.id}-${blk.startLineIdx}-${blk.kind}" },
            ) { _, parsedBlk ->
                val idx = parsedBlk.startLineIdx
                val raw = state.editorLines.getOrNull(idx) ?: parsedBlk.rawLines.firstOrNull().orEmpty()
                val isFolded = idx in state.editorFoldedLines
                val isActive = state.activeLineIdx in parsedBlk.startLineIdx..parsedBlk.endLineIdx
                val inFrontmatter = parsedBlk.kind == OutlinerBlockKind.Frontmatter || (fmRange != null && idx in fmRange)

                if (parsedBlk.kind == OutlinerBlockKind.Blank && !isActive) {
                    Spacer(
                        modifier = Modifier
                            .fillMaxWidth()
                            .height(6.dp)
                            .clearAndSetSemantics {}
                            .clickable { onSelectBlock(idx) },
                    )
                } else if (parsedBlk.kind == OutlinerBlockKind.Frontmatter) {
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(start = 16.dp)
                            .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
                            .background(p.layer2)
                            .border(1.dp, p.borderSubtle, RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
                            .padding(10.dp)
                            .testTag("editor-frontmatter-card"),
                        verticalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.SpaceBetween,
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Text(
                                BrulionMobileI18n.t(loc, "editor.frontmatter"),
                                color = p.inkMuted,
                                style = MaterialTheme.typography.labelSmall,
                            )
                            Surface(
                                shape = RoundedCornerShape(BrulionMobileMetrics.RadiusSm),
                                color = p.layer3,
                                modifier = Modifier
                                    .defaultMinSize(minWidth = BrulionMobileMetrics.MinTouchTarget, minHeight = BrulionMobileMetrics.MinTouchTarget)
                                    .testTag("editor-fold-$idx")
                                    .semantics {
                                        contentDescription = BrulionMobileI18n.t(loc, if (isFolded) "editor.unfold" else "editor.fold")
                                    }
                                    .clickable(role = Role.Button) { onToggleFold(idx) },
                            ) {
                                Box(contentAlignment = Alignment.Center) {
                                    Text(if (isFolded) "▸" else "▾", color = p.inkMuted, style = MaterialTheme.typography.labelMedium)
                                }
                            }
                        }
                        if (!isFolded) {
                            parsedBlk.rawLines.drop(1).dropLast(1).forEach { fmLine ->
                                Text(
                                    fmLine,
                                    color = p.inkFaint,
                                    style = MaterialTheme.typography.labelSmall.copy(fontFamily = fonts.mono),
                                )
                            }
                        }
                    }
                } else {
                    val effectiveToday = state.todayIso.ifBlank { systemBrulionClock().todayIso() }
                    val blk = BrulionBlockParser.parseBlock(idx, raw, effectiveToday, isEditing = isActive)
                    val indentDp = ((parsedBlk.indentColumns / 2).coerceIn(0, 6) * 14).dp
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(start = indentDp)
                            .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
                            .background(if (isActive) p.layer2 else androidx.compose.ui.graphics.Color.Transparent)
                            .clickable { onSelectBlock(idx) }
                            .padding(vertical = 6.dp, horizontal = 4.dp),
                        verticalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            verticalAlignment = Alignment.Top,
                            horizontalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            PhoneMarginTick(blk.tick)
                            if (parsedBlk.isFoldable && !inFrontmatter) {
                                Box(
                                    modifier = Modifier
                                        .size(width = 24.dp, height = 28.dp)
                                        .testTag("editor-fold-$idx")
                                        .semantics {
                                            role = Role.Button
                                            contentDescription = BrulionMobileI18n.t(loc, if (isFolded) "editor.unfold" else "editor.fold")
                                        }
                                        .clickable(role = Role.Button) { onToggleFold(idx) },
                                    contentAlignment = Alignment.Center,
                                ) {
                                    Text(
                                        if (isFolded) "▸" else "▾",
                                        color = p.inkFaint,
                                        style = MaterialTheme.typography.labelMedium,
                                    )
                                }
                            }
                            if (isActive) {
                                val blockLabel = BrulionMobileI18n.t(loc, "a11y.active_block_field")
                                BasicTextField(
                                    value = raw,
                                    onValueChange = onEditActiveBlock,
                                    textStyle = MaterialTheme.typography.bodyLarge.copy(color = p.ink),
                                    cursorBrush = SolidColor(p.coral),
                                    modifier = Modifier
                                        .weight(1f)
                                        .padding(end = 6.dp)
                                        .testTag("editor-active-block-input")
                                        .semantics { contentDescription = blockLabel },
                                )
                            } else if (parsedBlk.kind == OutlinerBlockKind.HorizontalRule) {
                                Box(
                                    modifier = Modifier
                                        .weight(1f)
                                        .padding(vertical = 12.dp)
                                        .height(1.dp)
                                        .background(p.borderStrong),
                                )
                            } else if (parsedBlk.kind == OutlinerBlockKind.CodeFence || parsedBlk.kind == OutlinerBlockKind.MathBlock) {
                                Column(
                                    modifier = Modifier
                                        .weight(1f)
                                        .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusSm))
                                        .background(p.layer3)
                                        .padding(10.dp),
                                ) {
                                    val codeBody = if (isFolded) {
                                        parsedBlk.rawLines.first()
                                    } else {
                                        parsedBlk.rawLines.joinToString("\n")
                                    }
                                    Text(
                                        text = codeBody,
                                        color = if (parsedBlk.kind == OutlinerBlockKind.MathBlock) p.violet else p.ink,
                                        style = MaterialTheme.typography.labelSmall.copy(fontFamily = fonts.mono),
                                    )
                                }
                            } else if (parsedBlk.kind == OutlinerBlockKind.Table) {
                                Column(
                                    modifier = Modifier
                                        .weight(1f)
                                        .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusSm))
                                        .background(p.layer2)
                                        .border(1.dp, p.borderSubtle, RoundedCornerShape(BrulionMobileMetrics.RadiusSm))
                                        .padding(8.dp),
                                    verticalArrangement = Arrangement.spacedBy(2.dp),
                                ) {
                                    parsedBlk.rawLines.forEach { tLine ->
                                        Text(
                                            text = tLine,
                                            color = p.ink,
                                            style = MaterialTheme.typography.labelSmall.copy(fontFamily = fonts.mono),
                                        )
                                    }
                                }
                            } else if (parsedBlk.kind == OutlinerBlockKind.Heading) {
                                val headingStyle = when (parsedBlk.headingLevel) {
                                    1 -> MaterialTheme.typography.headlineSmall
                                    2 -> MaterialTheme.typography.titleLarge
                                    else -> MaterialTheme.typography.titleMedium
                                }
                                Text(
                                    text = buildInlineMarkdownAnnotatedString(parsedBlk.displayText, p, fonts, onOpenWikilink, onOpenTag),
                                    color = p.ink,
                                    style = headingStyle,
                                    modifier = Modifier
                                        .weight(1f)
                                        .semantics { heading() },
                                )
                            } else if (parsedBlk.kind == OutlinerBlockKind.Quote || parsedBlk.kind == OutlinerBlockKind.Callout) {
                                Row(
                                    modifier = Modifier.weight(1f),
                                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                                ) {
                                    Box(
                                        modifier = Modifier
                                            .width(3.dp)
                                            .height(22.dp)
                                            .background(if (parsedBlk.kind == OutlinerBlockKind.Callout) p.amber else p.borderStrong),
                                    )
                                    Text(
                                        text = buildInlineMarkdownAnnotatedString(parsedBlk.displayText, p, fonts, onOpenWikilink, onOpenTag),
                                        color = if (parsedBlk.kind == OutlinerBlockKind.Callout) p.amber else p.inkMuted,
                                        style = MaterialTheme.typography.bodyLarge.copy(fontStyle = FontStyle.Italic),
                                        modifier = Modifier.weight(1f),
                                    )
                                }
                            } else {
                                Row(
                                    modifier = Modifier.weight(1f),
                                    verticalAlignment = Alignment.Top,
                                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                                ) {
                                    if (parsedBlk.kind == OutlinerBlockKind.Task || blk.isTask) {
                                        val isDone = parsedBlk.taskChecked ?: blk.taskDone
                                        val taskState = if (isDone) ToggleableState.On else ToggleableState.Off
                                        val taskStateLabel = BrulionMobileI18n.t(loc, if (isDone) "a11y.task_done" else "a11y.task_open")
                                        Box(
                                            modifier = Modifier
                                                .padding(top = 5.dp)
                                                .size(18.dp)
                                                .clip(RoundedCornerShape(5.dp))
                                                .background(if (isDone) p.greenTint else androidx.compose.ui.graphics.Color.Transparent)
                                                .border(1.5.dp, if (isDone) p.green else p.inkMuted, RoundedCornerShape(5.dp))
                                                .semantics {
                                                    role = Role.Checkbox
                                                    toggleableState = taskState
                                                    stateDescription = taskStateLabel
                                                    contentDescription = blk.displayText.ifBlank { taskStateLabel }
                                                }
                                                .clickable(role = Role.Checkbox) { onToggleBlockTask(idx) },
                                            contentAlignment = Alignment.Center,
                                        ) {
                                            if (isDone) {
                                                Icon(Icons.Outlined.Check, contentDescription = null, tint = p.green, modifier = Modifier.size(13.dp))
                                            }
                                        }
                                    } else if (parsedBlk.kind == OutlinerBlockKind.OrderedList) {
                                        Text(
                                            text = parsedBlk.listMarker,
                                            color = p.inkMuted,
                                            style = MaterialTheme.typography.bodyMedium,
                                            modifier = Modifier.padding(top = 2.dp),
                                        )
                                    } else if (parsedBlk.kind == OutlinerBlockKind.Bullet) {
                                        Box(
                                            modifier = Modifier
                                                .padding(top = 11.dp)
                                                .size(5.dp)
                                                .clip(CircleShape)
                                                .background(p.inkMuted),
                                        )
                                    }
                                    Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                                        val renderedBody = BrulionBlockParser.cleanDisplayText(parsedBlk.displayText.ifBlank { blk.displayText })
                                        val isDone = parsedBlk.taskChecked == true || blk.taskDone
                                        Text(
                                            text = buildInlineMarkdownAnnotatedString(renderedBody.ifBlank { " " }, p, fonts, onOpenWikilink, onOpenTag),
                                            color = if (isDone) p.inkMuted else p.ink,
                                            style = MaterialTheme.typography.bodyLarge.copy(
                                                textDecoration = if (isDone) TextDecoration.LineThrough else TextDecoration.None,
                                            ),
                                        )
                                        if (blk.tick == MarginTickKind.Reminder || blk.tick == MarginTickKind.Overdue || blk.tick == MarginTickKind.Agent) {
                                            val (bg, fg) = when (blk.tick) {
                                                MarginTickKind.Reminder -> p.amberTint to p.amber
                                                MarginTickKind.Overdue -> p.crimsonTint to p.crimsonText
                                                else -> p.violetTint to p.violet
                                            }
                                            Surface(shape = CircleShape, color = bg) {
                                                Text(
                                                    text = BrulionMobileI18n.tickLabel(loc, blk.tick, blk.tickLabel),
                                                    color = fg,
                                                    style = MaterialTheme.typography.labelSmall,
                                                    maxLines = 1,
                                                    softWrap = false,
                                                    modifier = Modifier.padding(horizontal = 8.dp, vertical = 2.dp),
                                                )
                                            }
                                        }
                                    }
                                }
                            }
                        }

                        // Compact action strip on the active block (indent/outdent/move/delete)
                        if (isActive && !inFrontmatter) {
                            FlowRow(
                                modifier = Modifier.padding(start = 14.dp),
                                horizontalArrangement = Arrangement.spacedBy(6.dp),
                                verticalArrangement = Arrangement.spacedBy(4.dp),
                            ) {
                                CompactActionButton(
                                    label = BrulionMobileI18n.t(loc, "editor.outdent"),
                                    primary = false,
                                    modifier = Modifier.testTag("editor-outdent-btn"),
                                ) { onOutdentBlock(idx) }
                                CompactActionButton(
                                    label = BrulionMobileI18n.t(loc, "editor.indent"),
                                    primary = false,
                                    modifier = Modifier.testTag("editor-indent-btn"),
                                ) { onIndentBlock(idx) }
                                CompactActionButton(
                                    label = BrulionMobileI18n.t(loc, "editor.move_up"),
                                    primary = false,
                                    modifier = Modifier.testTag("editor-move-up-btn"),
                                ) { onMoveBlockUp(idx) }
                                CompactActionButton(
                                    label = BrulionMobileI18n.t(loc, "editor.move_down"),
                                    primary = false,
                                    modifier = Modifier.testTag("editor-move-down-btn"),
                                ) { onMoveBlockDown(idx) }
                                CompactActionButton(
                                    label = BrulionMobileI18n.t(loc, "editor.delete_block"),
                                    primary = false,
                                    modifier = Modifier.testTag("editor-delete-btn"),
                                ) { onDeleteBlock(idx) }
                            }
                        }
                    }
                }
            }
        }
    }
}

/** Keyboard-docked single editing toolbar replacing the floating pill while editing a note. */
@Composable
private fun EditorBottomToolbar(
    state: MobileUiState,
    onAddBlock: () -> Unit,
    onToggleTask: () -> Unit,
    onDiscard: () -> Unit,
    onSave: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val p = LocalBrulionPalette.current
    val loc = state.locale
    Surface(
        modifier = modifier
            .fillMaxWidth()
            .testTag("editor-bottom-toolbar"),
        color = p.layer2,
        shadowElevation = 8.dp,
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 10.dp, vertical = 8.dp),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                Surface(
                    shape = RoundedCornerShape(BrulionMobileMetrics.RadiusMd),
                    color = p.layer3,
                    modifier = Modifier
                        .defaultMinSize(minHeight = BrulionMobileMetrics.MinTouchTarget)
                        .testTag("editor-add-block-btn")
                        .clickable(role = Role.Button, onClick = onAddBlock),
                ) {
                    Box(Modifier.padding(horizontal = 10.dp), contentAlignment = Alignment.Center) {
                        Text(
                            BrulionMobileI18n.t(loc, "editor.add_block"),
                            color = p.ink,
                            style = MaterialTheme.typography.labelMedium,
                            maxLines = 1,
                            softWrap = false,
                        )
                    }
                }
                Surface(
                    shape = RoundedCornerShape(BrulionMobileMetrics.RadiusMd),
                    color = p.layer3,
                    modifier = Modifier
                        .defaultMinSize(minHeight = BrulionMobileMetrics.MinTouchTarget)
                        .testTag("editor-task-btn")
                        .clickable(role = Role.Button, onClick = onToggleTask),
                ) {
                    Box(Modifier.padding(horizontal = 10.dp), contentAlignment = Alignment.Center) {
                        Text(
                            BrulionMobileI18n.t(loc, "editor.task"),
                            color = p.ink,
                            style = MaterialTheme.typography.labelMedium,
                            maxLines = 1,
                            softWrap = false,
                        )
                    }
                }
            }

            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                if (state.isCurrentPageDirty) {
                    Surface(
                        shape = RoundedCornerShape(BrulionMobileMetrics.RadiusMd),
                        color = p.crimsonTint,
                        modifier = Modifier
                            .defaultMinSize(minHeight = BrulionMobileMetrics.MinTouchTarget)
                            .testTag("editor-discard-btn")
                            .clickable(role = Role.Button, onClick = onDiscard),
                    ) {
                        Box(Modifier.padding(horizontal = 10.dp), contentAlignment = Alignment.Center) {
                            Text(
                                BrulionMobileI18n.t(loc, "editor.discard"),
                                color = p.crimsonText,
                                style = MaterialTheme.typography.labelMedium,
                                maxLines = 1,
                                softWrap = false,
                            )
                        }
                    }
                }
                Surface(
                    shape = RoundedCornerShape(BrulionMobileMetrics.RadiusMd),
                    color = if (state.isCurrentPageDirty) p.coral else p.layer3,
                    modifier = Modifier
                        .defaultMinSize(minHeight = BrulionMobileMetrics.MinTouchTarget)
                        .testTag("editor-save-btn")
                        .clickable(role = Role.Button, onClick = onSave),
                ) {
                    Box(Modifier.padding(horizontal = 14.dp), contentAlignment = Alignment.Center) {
                        Text(
                            if (state.isCurrentPageDirty) BrulionMobileI18n.t(loc, "editor.save") else BrulionMobileI18n.t(loc, "editor.saved"),
                            color = if (state.isCurrentPageDirty) p.onCoral else p.inkMuted,
                            style = MaterialTheme.typography.labelLarge,
                            maxLines = 1,
                            softWrap = false,
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun AllPagesScreen(
    state: MobileUiState,
    bottomInsetPadding: androidx.compose.ui.unit.Dp,
    onFilterChange: (String) -> Unit,
    onOpenPage: (String) -> Unit,
    onCreateNew: () -> Unit,
) {
    val p = LocalBrulionPalette.current
    val loc = state.locale
    val filtered = state.pages.filter {
        val q = state.pageFilter.trim()
        q.isEmpty() || it.title.contains(q, ignoreCase = true) || it.path.contains(q, ignoreCase = true)
    }

    LazyColumn(
        modifier = Modifier
            .fillMaxSize()
            .background(p.ground)
            .testTag("all-pages-view"),
        contentPadding = PaddingValues(start = 18.dp, end = 18.dp, top = 14.dp, bottom = bottomInsetPadding),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        item {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                val filterLabel = BrulionMobileI18n.t(loc, "pages.filter_placeholder")
                Box(
                    modifier = Modifier
                        .weight(1f)
                        .defaultMinSize(minHeight = BrulionMobileMetrics.MinTouchTarget)
                        .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
                        .background(p.layer2)
                        .padding(horizontal = 12.dp, vertical = 10.dp),
                    contentAlignment = Alignment.CenterStart,
                ) {
                    BasicTextField(
                        value = state.pageFilter,
                        onValueChange = onFilterChange,
                        textStyle = MaterialTheme.typography.bodyMedium.copy(color = p.ink),
                        cursorBrush = SolidColor(p.coral),
                        singleLine = true,
                        modifier = Modifier
                            .fillMaxWidth()
                            .testTag("pages-filter-input")
                            .semantics { contentDescription = filterLabel },
                        decorationBox = { inner ->
                            if (state.pageFilter.isEmpty()) {
                                Text(
                                    filterLabel,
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
                Surface(
                    shape = RoundedCornerShape(BrulionMobileMetrics.RadiusMd),
                    color = p.coral,
                    modifier = Modifier
                        .defaultMinSize(minHeight = BrulionMobileMetrics.MinTouchTarget)
                        .clickable(role = Role.Button, onClick = onCreateNew),
                ) {
                    Box(Modifier.padding(horizontal = 14.dp), contentAlignment = Alignment.Center) {
                        Text(
                            BrulionMobileI18n.t(loc, "drawer.new_short"),
                            color = p.onCoral,
                            style = MaterialTheme.typography.labelLarge,
                            maxLines = 1,
                            softWrap = false,
                        )
                    }
                }
            }
        }

        items(filtered) { pg ->
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .defaultMinSize(minHeight = BrulionMobileMetrics.ComfortableTouchTarget)
                    .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
                    .background(p.layer2)
                    .clickable { onOpenPage(pg.path) }
                    .padding(horizontal = 14.dp, vertical = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    Text(pg.title, color = p.ink, style = MaterialTheme.typography.titleMedium)
                    Text(pg.path, color = p.inkFaint, style = MaterialTheme.typography.labelSmall)
                }
                Spacer(Modifier.width(8.dp))
                Text(
                    "${BrulionMobileI18n.tp(loc, "words", pg.wordCount)} · ${BrulionMobileI18n.tp(loc, "tasks", pg.taskCount)}",
                    color = p.inkMuted,
                    style = MaterialTheme.typography.labelSmall,
                    maxLines = 1,
                    softWrap = false,
                )
            }
        }
    }
}

@Composable
private fun TasksScreen(
    state: MobileUiState,
    bottomInsetPadding: androidx.compose.ui.unit.Dp,
    onToggleTask: (String, Int) -> Unit,
    onToggleShowCompleted: () -> Unit,
) {
    val p = LocalBrulionPalette.current
    val loc = state.locale
    val overdueTasks = state.tasks.filter { !it.done && it.overdue }
    val activeTasks = state.tasks.filter { !it.done && !it.overdue }
    val doneTasks = state.tasks.filter { it.done }

    LazyColumn(
        modifier = Modifier
            .fillMaxSize()
            .background(p.ground)
            .testTag("tasks-view"),
        contentPadding = PaddingValues(start = 18.dp, end = 18.dp, top = 14.dp, bottom = bottomInsetPadding),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        item {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    "${state.openTaskCount} ${BrulionMobileI18n.t(loc, "tasks.open_suffix")} · ${state.overdueTaskCount} ${BrulionMobileI18n.t(loc, "tasks.overdue_chip")}",
                    color = if (state.overdueTaskCount > 0) p.crimsonText else p.inkMuted,
                    style = MaterialTheme.typography.labelMedium,
                    maxLines = 2,
                    modifier = Modifier.weight(1f),
                )
                Surface(
                    shape = CircleShape,
                    color = p.layer3,
                    modifier = Modifier
                        .defaultMinSize(minHeight = BrulionMobileMetrics.MinTouchTarget)
                        .clickable(onClick = onToggleShowCompleted),
                ) {
                    Box(Modifier.padding(horizontal = 12.dp), contentAlignment = Alignment.Center) {
                        Text(
                            if (state.showCompletedTasks) {
                                BrulionMobileI18n.t(loc, "tasks.hide_done")
                            } else {
                                "${BrulionMobileI18n.t(loc, "tasks.show_done")} (${doneTasks.size})"
                            },
                            color = p.ink,
                            style = MaterialTheme.typography.labelMedium,
                            maxLines = 1,
                            softWrap = false,
                        )
                    }
                }
            }
        }

        if (overdueTasks.isNotEmpty()) {
            item {
                Text(
                    "${BrulionMobileI18n.t(loc, "tasks.overdue")} (${overdueTasks.size})",
                    color = p.crimsonText,
                    style = MaterialTheme.typography.labelMedium,
                )
            }
            items(overdueTasks) { t ->
                MobileTaskRowCard(locale = loc, t = t, onToggleTask = onToggleTask)
            }
        }

        if (activeTasks.isNotEmpty()) {
            item {
                Text(
                    "${BrulionMobileI18n.t(loc, "tasks.active")} (${activeTasks.size})",
                    color = p.inkMuted,
                    style = MaterialTheme.typography.labelMedium,
                )
            }
            items(activeTasks) { t ->
                MobileTaskRowCard(locale = loc, t = t, onToggleTask = onToggleTask)
            }
        }

        if (state.showCompletedTasks && doneTasks.isNotEmpty()) {
            item {
                Text(
                    "${BrulionMobileI18n.t(loc, "tasks.completed")} (${doneTasks.size})",
                    color = p.inkMuted,
                    style = MaterialTheme.typography.labelMedium,
                )
            }
            items(doneTasks) { t ->
                MobileTaskRowCard(locale = loc, t = t, onToggleTask = onToggleTask)
            }
        }
    }
}

@Composable
private fun MobileTaskRowCard(
    locale: MobileLocale,
    t: TaskItem,
    onToggleTask: (String, Int) -> Unit,
) {
    val p = LocalBrulionPalette.current
    val taskState = if (t.done) ToggleableState.On else ToggleableState.Off
    val taskStateLabel = BrulionMobileI18n.t(locale, if (t.done) "a11y.task_done" else "a11y.task_open")
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .defaultMinSize(minHeight = BrulionMobileMetrics.ComfortableTouchTarget)
            .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
            .background(p.layer2)
            .semantics(mergeDescendants = true) {
                role = Role.Checkbox
                toggleableState = taskState
                stateDescription = taskStateLabel
            }
            .clickable(role = Role.Checkbox) { onToggleTask(t.path, t.lineIdx) }
            .padding(12.dp),
        verticalAlignment = Alignment.Top,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Box(
            modifier = Modifier
                .padding(top = 4.dp)
                .size(20.dp)
                .clip(RoundedCornerShape(5.dp))
                .background(if (t.done) p.greenTint else androidx.compose.ui.graphics.Color.Transparent)
                .border(1.5.dp, if (t.done) p.green else p.inkMuted, RoundedCornerShape(5.dp)),
            contentAlignment = Alignment.Center,
        ) {
            if (t.done) {
                Icon(Icons.Outlined.Check, contentDescription = null, tint = p.green, modifier = Modifier.size(14.dp))
            }
        }
        Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text(
                t.text,
                color = if (t.done) p.inkMuted else p.ink,
                style = MaterialTheme.typography.bodyLarge,
            )
            Row(
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    t.pageTitle,
                    color = p.inkFaint,
                    style = MaterialTheme.typography.labelSmall,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                if (t.overdue) {
                    Surface(shape = CircleShape, color = p.crimsonTint) {
                        Text(
                            "${t.due} · ${BrulionMobileI18n.t(locale, "tasks.overdue_chip")}",
                            color = p.crimsonText,
                            style = MaterialTheme.typography.labelSmall,
                            maxLines = 1,
                            softWrap = false,
                            modifier = Modifier.padding(horizontal = 8.dp, vertical = 2.dp),
                        )
                    }
                } else if (t.due.isNotEmpty() && !t.done && t.due != t.pageTitle) {
                    Text(t.due, color = p.inkMuted, style = MaterialTheme.typography.labelSmall)
                }
                if (t.hasReminder && !t.done) {
                    Surface(shape = CircleShape, color = p.amberTint) {
                        Text(
                            if (t.reminderTime == "alarm") BrulionMobileI18n.t(locale, "tasks.alarm_label") else t.reminderTime,
                            color = p.amber,
                            style = MaterialTheme.typography.labelSmall,
                            maxLines = 1,
                            softWrap = false,
                            modifier = Modifier.padding(horizontal = 8.dp, vertical = 2.dp),
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun SearchScreen(
    state: MobileUiState,
    bottomInsetPadding: androidx.compose.ui.unit.Dp,
    onQueryChange: (String) -> Unit,
    onOpenPage: (String) -> Unit,
) {
    val p = LocalBrulionPalette.current
    val loc = state.locale
    LazyColumn(
        modifier = Modifier
            .fillMaxSize()
            .background(p.ground)
            .testTag("search-view"),
        contentPadding = PaddingValues(start = 18.dp, end = 18.dp, top = 14.dp, bottom = bottomInsetPadding),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        item {
            val searchLabel = BrulionMobileI18n.t(loc, "search.placeholder")
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .defaultMinSize(minHeight = BrulionMobileMetrics.ComfortableTouchTarget)
                    .clip(CircleShape)
                    .background(p.layer2)
                    .padding(horizontal = 16.dp, vertical = 12.dp),
                contentAlignment = Alignment.CenterStart,
            ) {
                BasicTextField(
                    value = state.searchQuery,
                    onValueChange = onQueryChange,
                    textStyle = MaterialTheme.typography.bodyMedium.copy(color = p.ink),
                    cursorBrush = SolidColor(p.coral),
                    singleLine = true,
                    modifier = Modifier
                        .fillMaxWidth()
                        .testTag("search-query-input")
                        .semantics { contentDescription = searchLabel },
                    decorationBox = { inner ->
                        if (state.searchQuery.isEmpty()) {
                            Text(
                                searchLabel,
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

        if (state.searchHits.isEmpty()) {
            item {
                Text(
                    if (state.searchQuery.isBlank()) {
                        BrulionMobileI18n.t(loc, "search.empty_prompt")
                    } else {
                        BrulionMobileI18n.noResultsFor(loc, state.searchQuery)
                    },
                    color = p.inkMuted,
                    style = MaterialTheme.typography.bodyMedium,
                    modifier = Modifier.padding(top = 8.dp),
                )
            }
        } else {
            items(state.searchHits) { hit ->
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
                        .background(p.layer2)
                        .clickable { onOpenPage(hit.path) }
                        .padding(14.dp),
                    verticalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    Text(hit.title, color = p.ink, style = MaterialTheme.typography.titleMedium)
                    Text(hit.snippet, color = p.inkMuted, style = MaterialTheme.typography.bodyMedium)
                    Text(hit.path, color = p.linkBlue, style = MaterialTheme.typography.labelSmall)
                }
            }
        }
    }
}

@Composable
private fun SecondaryDestinationOverview(
    destination: MobileDestination,
    controller: BrulionMobileController,
    state: MobileUiState,
    bottomInsetPadding: androidx.compose.ui.unit.Dp,
    onOpenPage: (String) -> Unit,
) {
    val p = LocalBrulionPalette.current
    val loc = state.locale
    val secondaryTag = when (destination) {
        MobileDestination.Agents -> "agents-view"
        MobileDestination.Tags -> "tags-view"
        MobileDestination.Calendar -> "calendar-view"
        MobileDestination.Graph -> "graph-view"
        else -> "dest-${destination.id}"
    }
    LazyColumn(
        modifier = Modifier
            .fillMaxSize()
            .background(p.ground)
            .testTag(secondaryTag),
        contentPadding = PaddingValues(start = 18.dp, end = 18.dp, top = 16.dp, bottom = bottomInsetPadding),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        when (destination) {
            MobileDestination.Agents -> {
                item {
                    AgentStreamQueueCard(controller = controller, state = state)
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
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            Text(BrulionMobileI18n.t(loc, "agents.header"), color = p.ink, style = MaterialTheme.typography.titleMedium)
                            Surface(shape = CircleShape, color = p.violetTint) {
                                Text(
                                    BrulionMobileI18n.t(loc, "agents.phase1"),
                                    color = p.violet,
                                    style = MaterialTheme.typography.labelSmall,
                                    maxLines = 1,
                                    softWrap = false,
                                    modifier = Modifier.padding(horizontal = 8.dp, vertical = 2.dp),
                                )
                            }
                        }
                        Text(
                            BrulionMobileI18n.tcbStatusLine(loc, state.cryptoTcb),
                            color = if (state.cryptoTcb.bloodFailClosedVerified && state.cryptoTcb.rustFfiAvailable) p.green else p.crimsonText,
                            style = MaterialTheme.typography.labelSmall,
                        )
                        Text(
                            BrulionMobileI18n.t(loc, "agents.phase2_note"),
                            color = p.inkMuted,
                            style = MaterialTheme.typography.bodyMedium,
                        )
                    }
                }
                val agentBlocks = state.journalDays.flatMap { day ->
                    day.blocks.filter { it.tick == MarginTickKind.Agent }.map { blk -> Triple(day.path, day.heading, blk.displayText) }
                }
                item {
                    Text(
                        "${BrulionMobileI18n.t(loc, "agents.activity")} (${agentBlocks.size})",
                        color = p.inkMuted,
                        style = MaterialTheme.typography.labelMedium,
                    )
                }
                if (agentBlocks.isEmpty()) {
                    item {
                        Text(BrulionMobileI18n.t(loc, "agents.empty"), color = p.inkFaint, style = MaterialTheme.typography.bodyMedium)
                    }
                } else {
                    items(agentBlocks) { (path, heading, text) ->
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
                                .background(p.layer2)
                                .clickable { onOpenPage(path) }
                                .padding(14.dp),
                            verticalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.SpaceBetween,
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Text(heading, color = p.ink, style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f))
                                Surface(shape = CircleShape, color = p.violetTint) {
                                    Text(
                                        BrulionMobileI18n.t(loc, "agents.tag"),
                                        color = p.violet,
                                        style = MaterialTheme.typography.labelSmall,
                                        maxLines = 1,
                                        softWrap = false,
                                        modifier = Modifier.padding(horizontal = 8.dp, vertical = 2.dp),
                                    )
                                }
                            }
                            Text(text, color = p.ink, style = MaterialTheme.typography.bodyLarge)
                            Text(path, color = p.inkFaint, style = MaterialTheme.typography.labelSmall)
                        }
                    }
                }
            }
            MobileDestination.Tags -> {
                val tagMap = linkedMapOf<String, MutableList<PageMeta>>()
                state.pages.forEach { pg ->
                    pg.tags.forEach { tag ->
                        tagMap.getOrPut(tag) { mutableListOf() }.add(pg)
                    }
                }
                val sortedTags = tagMap.entries.sortedByDescending { it.value.size }
                item {
                    Text(
                        BrulionMobileI18n.tagsAcrossNotes(loc, sortedTags.size, state.pages.size),
                        color = p.inkMuted,
                        style = MaterialTheme.typography.labelMedium,
                    )
                }
                items(sortedTags) { (tag, pagesForTag) ->
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
                            .background(p.layer2)
                            .clickable { onOpenPage(pagesForTag.first().path) }
                            .padding(14.dp),
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.SpaceBetween,
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Surface(shape = CircleShape, color = p.violetTint) {
                                Text(
                                    "#$tag",
                                    color = p.violet,
                                    style = MaterialTheme.typography.labelMedium,
                                    maxLines = 1,
                                    softWrap = false,
                                    modifier = Modifier.padding(horizontal = 10.dp, vertical = 3.dp),
                                )
                            }
                            Text(
                                BrulionMobileI18n.tp(loc, "notes", pagesForTag.size),
                                color = p.inkMuted,
                                style = MaterialTheme.typography.labelSmall,
                            )
                        }
                        Text(
                            pagesForTag.joinToString(" · ") { it.title },
                            color = p.ink,
                            style = MaterialTheme.typography.bodyMedium,
                        )
                    }
                }
            }
            MobileDestination.Calendar -> {
                item {
                    Text(
                        "${BrulionMobileI18n.t(loc, "calendar.journal_dates")} (${state.journalDays.size})",
                        color = p.inkMuted,
                        style = MaterialTheme.typography.labelMedium,
                    )
                }
                items(state.journalDays) { day ->
                    val wordLbl = BrulionMobileI18n.tp(loc, "words", day.wordCount)
                    val taskLbl = BrulionMobileI18n.tp(loc, "tasks", day.taskCount)
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .defaultMinSize(minHeight = BrulionMobileMetrics.ComfortableTouchTarget)
                            .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
                            .background(p.layer2)
                            .clickable { onOpenPage(day.path) }
                            .padding(14.dp),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                            Text(day.heading, color = p.ink, style = MaterialTheme.typography.titleMedium)
                            Text("${day.date} · $wordLbl · $taskLbl", color = p.inkMuted, style = MaterialTheme.typography.labelSmall)
                        }
                        if (day.isToday) {
                            Spacer(Modifier.width(8.dp))
                            Surface(shape = CircleShape, color = p.coral) {
                                Text(
                                    BrulionMobileI18n.t(loc, "journal.today"),
                                    color = p.onCoral,
                                    style = MaterialTheme.typography.labelSmall,
                                    maxLines = 1,
                                    softWrap = false,
                                    modifier = Modifier.padding(horizontal = 8.dp, vertical = 2.dp),
                                )
                            }
                        }
                    }
                }
                val scheduled = state.tasks.filter { !it.done && it.due.isNotEmpty() }.sortedBy { it.due }
                if (scheduled.isNotEmpty()) {
                    item {
                        Text(
                            "${BrulionMobileI18n.t(loc, "calendar.deadlines")} (${scheduled.size})",
                            color = p.inkMuted,
                            style = MaterialTheme.typography.labelMedium,
                        )
                    }
                    items(scheduled) { t ->
                        val sourceLabel = if (t.pageTitle == t.due) BrulionMobileI18n.t(loc, "nav.journal") else t.pageTitle
                        val metaText = if (t.overdue) {
                            "${t.due} · ${BrulionMobileI18n.t(loc, "tasks.overdue_chip")} · $sourceLabel"
                        } else if (t.hasReminder && t.reminderTime.isNotEmpty()) {
                            "${t.due} · ${t.reminderTime} · $sourceLabel"
                        } else {
                            "${t.due} · $sourceLabel"
                        }
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
                                .background(p.layer2)
                                .clickable { onOpenPage(t.path) }
                                .padding(12.dp),
                            verticalArrangement = Arrangement.spacedBy(4.dp),
                        ) {
                            Text(t.text, color = p.ink, style = MaterialTheme.typography.bodyMedium)
                            Text(
                                metaText,
                                color = if (t.overdue) p.crimsonText else p.inkMuted,
                                style = MaterialTheme.typography.labelSmall,
                            )
                        }
                    }
                }
            }
            MobileDestination.Graph -> {
                val linked = state.pages.sortedByDescending { it.linkCount }
                val totalLinks = linked.sumOf { it.linkCount }
                item {
                    InteractiveGraphBoardCard(
                        controller = controller,
                        state = state,
                        onOpenPage = onOpenPage,
                    )
                }
                item {
                    Text(
                        "${BrulionMobileI18n.t(loc, "graph.connections")} (${BrulionMobileI18n.tp(loc, "links", totalLinks)})",
                        color = p.inkMuted,
                        style = MaterialTheme.typography.labelMedium,
                    )
                }
                items(linked) { pg ->
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .defaultMinSize(minHeight = BrulionMobileMetrics.ComfortableTouchTarget)
                            .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
                            .background(p.layer2)
                            .clickable { onOpenPage(pg.path) }
                            .padding(14.dp),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                            Text(pg.title, color = p.ink, style = MaterialTheme.typography.titleMedium)
                            Text(pg.path, color = p.inkFaint, style = MaterialTheme.typography.labelSmall)
                        }
                        Spacer(Modifier.width(8.dp))
                        Text(
                            BrulionMobileI18n.tp(loc, "links", pg.linkCount),
                            color = p.linkBlue,
                            style = MaterialTheme.typography.labelMedium,
                            maxLines = 1,
                            softWrap = false,
                        )
                    }
                }
            }
            else -> {
                item {
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
                            .background(p.layer2)
                            .padding(16.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Text(BrulionMobileI18n.destinationLabel(loc, destination), color = p.ink, style = MaterialTheme.typography.headlineSmall)
                        Text(
                            BrulionMobileI18n.t(loc, "plugin.phase2_note"),
                            color = p.inkMuted,
                            style = MaterialTheme.typography.bodyMedium,
                        )
                    }
                }
            }
        }
    }
}

@Composable
internal fun CryptoTcbCompactPill(
    locale: MobileLocale,
    report: CryptoTcbReport,
) {
    val p = LocalBrulionPalette.current
    val ok = report.bloodFailClosedVerified && report.rustFfiAvailable
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
            .background(if (ok) p.greenTint else p.crimsonTint)
            .padding(horizontal = 10.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Icon(
            Icons.Outlined.Lock,
            contentDescription = null,
            tint = if (ok) p.green else p.crimsonText,
            modifier = Modifier.size(16.dp),
        )
        Text(
            text = if (ok) BrulionMobileI18n.t(locale, "tcb.verified") else BrulionMobileI18n.t(locale, "tcb.unverified"),
            color = if (ok) p.green else p.crimsonText,
            style = MaterialTheme.typography.labelSmall,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun UnsavedChangesModal(
    locale: MobileLocale,
    onSave: () -> Unit,
    onDiscard: () -> Unit,
    onCancel: () -> Unit,
) {
    val p = LocalBrulionPalette.current
    val closeModalLabel = BrulionMobileI18n.t(locale, "a11y.close_modal")
    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(p.scrimModal)
            .clickable(role = Role.Button, onClickLabel = closeModalLabel, onClick = onCancel)
            .testTag("unsaved-changes-modal"),
        contentAlignment = Alignment.Center,
    ) {
        Column(
            modifier = Modifier
                .padding(horizontal = 24.dp)
                .fillMaxWidth()
                .clip(RoundedCornerShape(18.dp))
                .background(p.layer3)
                .border(1.dp, p.borderStrong, RoundedCornerShape(18.dp))
                .clickable(enabled = false) {}
                .semantics { liveRegion = LiveRegionMode.Assertive }
                .padding(20.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            Text(
                BrulionMobileI18n.t(locale, "unsaved.title"),
                color = p.ink,
                style = MaterialTheme.typography.titleLarge,
                modifier = Modifier.semantics { heading() },
            )
            Text(
                BrulionMobileI18n.t(locale, "unsaved.body"),
                color = p.inkMuted,
                style = MaterialTheme.typography.bodyMedium,
            )
            FlowRow(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Surface(
                    shape = RoundedCornerShape(BrulionMobileMetrics.RadiusMd),
                    color = p.layer4,
                    modifier = Modifier
                        .defaultMinSize(minHeight = BrulionMobileMetrics.MinTouchTarget)
                        .testTag("unsaved-cancel-btn")
                        .clickable(role = Role.Button, onClick = onCancel),
                ) {
                    Box(Modifier.padding(horizontal = 12.dp), contentAlignment = Alignment.Center) {
                        Text(
                            BrulionMobileI18n.t(locale, "unsaved.cancel"),
                            color = p.ink,
                            style = MaterialTheme.typography.labelMedium,
                            maxLines = 1,
                            softWrap = false,
                        )
                    }
                }
                Surface(
                    shape = RoundedCornerShape(BrulionMobileMetrics.RadiusMd),
                    color = p.crimsonTint,
                    modifier = Modifier
                        .defaultMinSize(minHeight = BrulionMobileMetrics.MinTouchTarget)
                        .testTag("unsaved-discard-btn")
                        .clickable(role = Role.Button, onClick = onDiscard),
                ) {
                    Box(Modifier.padding(horizontal = 12.dp), contentAlignment = Alignment.Center) {
                        Text(
                            BrulionMobileI18n.t(locale, "editor.discard"),
                            color = p.crimsonText,
                            style = MaterialTheme.typography.labelMedium,
                            maxLines = 1,
                            softWrap = false,
                        )
                    }
                }
                Surface(
                    shape = RoundedCornerShape(BrulionMobileMetrics.RadiusMd),
                    color = p.coral,
                    modifier = Modifier
                        .defaultMinSize(minHeight = BrulionMobileMetrics.MinTouchTarget)
                        .testTag("unsaved-save-btn")
                        .clickable(role = Role.Button, onClick = onSave),
                ) {
                    Box(Modifier.padding(horizontal = 14.dp), contentAlignment = Alignment.Center) {
                        Text(
                            BrulionMobileI18n.t(locale, "editor.save"),
                            color = p.onCoral,
                            style = MaterialTheme.typography.labelLarge,
                            maxLines = 1,
                            softWrap = false,
                        )
                    }
                }
            }
        }
    }
}

private fun iconForDestination(dest: MobileDestination): ImageVector = when (dest) {
    MobileDestination.Journal -> Icons.Outlined.Book
    MobileDestination.Calendar -> Icons.Outlined.CalendarMonth
    MobileDestination.Tasks -> Icons.Outlined.TaskAlt
    MobileDestination.Flashcards -> Icons.Outlined.Style
    MobileDestination.Habits -> Icons.Outlined.CheckCircle
    MobileDestination.Gym -> Icons.Outlined.FitnessCenter
    MobileDestination.Canvas -> Icons.Outlined.Brush
    MobileDestination.Bases -> Icons.Outlined.TableChart
    MobileDestination.AllPages, MobileDestination.Page -> Icons.Outlined.Description
    MobileDestination.Tags -> Icons.Outlined.Tag
    MobileDestination.Graph -> Icons.Outlined.Hub
    MobileDestination.Search -> Icons.Outlined.Search
    MobileDestination.Attachments -> Icons.Outlined.AttachFile
    MobileDestination.Agents -> Icons.Outlined.AutoAwesome
    MobileDestination.Projects -> Icons.Outlined.Code
    MobileDestination.Extensions, MobileDestination.Extension -> Icons.Outlined.Extension
    MobileDestination.Settings -> Icons.Outlined.Settings
    MobileDestination.Pdf -> Icons.Outlined.PictureAsPdf
    MobileDestination.WebViewer -> Icons.Outlined.Language
}
