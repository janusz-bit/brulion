package io.github.januszbit.brulion.mobile

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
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
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

/**
 * Full Settings screen covering all 20 canonical `SettingsSectionId` sections:
 * `appearance`, `editor`, `layout`, `shortcuts`, `language`, `vault`, `sync`, `ai`,
 * `media`, `security`, `reminders`, `backups`, `system`, `about`, `integrations`,
 * `automation`, `io`, `publish`, `extensions`, and `android`.
 */
@Composable
internal fun FullSettingsScreen(
    controller: BrulionMobileController,
    state: MobileUiState,
    bottomInsetPadding: Dp,
) {
    val p = LocalBrulionPalette.current
    val loc = state.locale
    val sec = state.activeSettingsSection

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(start = 18.dp, end = 18.dp, top = 14.dp, bottom = bottomInsetPadding)
            .testTag("settings-screen"),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        // Horizontal scrollable section chip strip covering ALL 20 canonical SettingsSectionId entries
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            MobileSettingsSection.entries.forEach { entry ->
                val selected = sec == entry
                Surface(
                    shape = CircleShape,
                    color = if (selected) p.coral else p.layer2,
                    modifier = Modifier
                        .defaultMinSize(minHeight = BrulionMobileMetrics.MinTouchTarget)
                        .testTag("settings-sec-${entry.id}")
                        .clickable { controller.selectSettingsSection(entry) },
                ) {
                    Box(Modifier.padding(horizontal = 12.dp), contentAlignment = Alignment.Center) {
                        Text(
                            text = BrulionMobileI18n.settingsSectionLabel(loc, entry),
                            color = if (selected) p.onCoral else p.inkMuted,
                            style = MaterialTheme.typography.labelMedium,
                            maxLines = 1,
                            softWrap = false,
                        )
                    }
                }
            }
        }

        state.hostStatusBanner?.let { banner ->
            if (banner.kind != HostStatusKind.Ok) {
                HostStatusBannerCard(banner = banner, onDismiss = controller::dismissHostStatusBanner)
            }
        }

        when (sec) {
            MobileSettingsSection.Appearance -> {
                ToggleCard(
                    title = BrulionMobileI18n.t(loc, "settings.dark_title"),
                    subtitle = BrulionMobileI18n.t(loc, "settings.dark_subtitle"),
                    checked = state.darkTheme,
                    onToggle = controller::toggleTheme,
                )
            }

            MobileSettingsSection.Language -> {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
                        .background(p.layer2)
                        .padding(14.dp),
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    Text(BrulionMobileI18n.t(loc, "settings.language"), color = p.ink, style = MaterialTheme.typography.titleMedium)
                    Text(BrulionMobileI18n.t(loc, "settings.language_desc"), color = p.inkMuted, style = MaterialTheme.typography.labelMedium)
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        MobileLocale.entries.forEach { option ->
                            val selected = loc == option
                            Surface(
                                shape = RoundedCornerShape(BrulionMobileMetrics.RadiusSm),
                                color = if (selected) p.coral else p.layer3,
                                modifier = Modifier
                                    .weight(1f)
                                    .defaultMinSize(minHeight = BrulionMobileMetrics.MinTouchTarget)
                                    .clickable { controller.setLocale(option) },
                            ) {
                                Box(contentAlignment = Alignment.Center, modifier = Modifier.padding(horizontal = 8.dp)) {
                                    Text(
                                        option.nativeLabel,
                                        color = if (selected) p.onCoral else p.ink,
                                        style = MaterialTheme.typography.labelMedium,
                                        maxLines = 1,
                                        softWrap = false,
                                    )
                                }
                            }
                        }
                    }
                    if (state.i18nEngineSample.isNotEmpty()) {
                        Text(
                            "Blood i18n: ${state.i18nEngineSample}",
                            color = p.inkFaint,
                            style = MaterialTheme.typography.labelSmall,
                        )
                    }
                }
            }

            MobileSettingsSection.Security -> {
                ToggleCard(
                    title = BrulionMobileI18n.t(loc, "lock.screen_protect"),
                    subtitle = "FLAG_SECURE=${state.shouldEnableFlagSecure} (locked=${state.appLocked}, encrypted=${state.activeNoteEncrypted}, explicit=${state.explicitScreenProtection})",
                    checked = state.explicitScreenProtection,
                    onToggle = { controller.setExplicitScreenProtection(!state.explicitScreenProtection) },
                )
                AppLockSettingsCard(controller = controller, state = state)
                EncryptedNoteSettingsCard(controller = controller, state = state)
                TcbCard(controller = controller, state = state)
            }

            MobileSettingsSection.Reminders -> {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
                        .background(p.layer2)
                        .padding(14.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Text(BrulionMobileI18n.settingsSectionLabel(loc, sec), color = p.ink, style = MaterialTheme.typography.titleMedium)
                    val rem = state.nextDueReminder
                    if (rem != null) {
                        Text(
                            text = if (rem.redacted) {
                                "${BrulionMobileI18n.t(loc, "reminders.locked_title")} (redacted)"
                            } else {
                                "${rem.title} — ${rem.body}"
                            },
                            color = if (rem.redacted) p.amber else p.ink,
                            style = MaterialTheme.typography.bodyMedium,
                        )
                    } else {
                        Text("No reconciled reminder loaded yet.", color = p.inkMuted, style = MaterialTheme.typography.bodyMedium)
                    }
                    CompactActionButton(label = BrulionMobileI18n.t(loc, "reminders.reconcile"), primary = true) {
                        controller.reconcileSampleReminders()
                    }
                }
            }

            MobileSettingsSection.Sync -> {
                SettingsHostTestCard(
                    title = BrulionMobileI18n.settingsSectionLabel(loc, sec),
                    body = "Remote HTTPS/GitHub sync requires an audited rustls transport adapter; Blood fails closed with host_tls_required.",
                    commandLabel = "Test github_sync_now",
                    onClick = { controller.runHostCommand("github_sync_now", "{}") },
                )
            }

            MobileSettingsSection.Ai -> {
                SettingsHostTestCard(
                    title = BrulionMobileI18n.settingsSectionLabel(loc, sec),
                    body = "LLM inference & streaming require an external host AI runtime; Blood fails closed with host_runtime_required.",
                    commandLabel = "Test ai_test_connection",
                    onClick = { controller.runHostCommand("ai_test_connection", "{}") },
                )
            }

            MobileSettingsSection.Publish -> {
                SettingsHostTestCard(
                    title = BrulionMobileI18n.settingsSectionLabel(loc, sec),
                    body = "Publishing targets require audited HTTPS/TLS host transport (host_tls_required).",
                    commandLabel = "Test publish_test_target",
                    onClick = { controller.runHostCommand("publish_test_target", "{}") },
                )
            }

            MobileSettingsSection.Backups -> {
                SettingsHostTestCard(
                    title = BrulionMobileI18n.settingsSectionLabel(loc, sec),
                    body = "Open BackupsView to create or inspect vault backups via live Blood RPCs.",
                    commandLabel = BrulionMobileI18n.t(loc, "aux.backups"),
                    onClick = { controller.openAuxiliaryView(MobileAuxiliaryView.BackupsView) },
                )
            }

            MobileSettingsSection.System -> {
                TcbCard(controller = controller, state = state)
                SettingsHostTestCard(
                    title = "Diagnostics",
                    body = "Open LogsView backed by diag_get_logs / diag_log_event.",
                    commandLabel = BrulionMobileI18n.t(loc, "aux.logs"),
                    onClick = { controller.openAuxiliaryView(MobileAuxiliaryView.LogsView) },
                )
            }

            MobileSettingsSection.About -> {
                InfoSectionCard(
                    title = BrulionMobileI18n.settingsSectionLabel(loc, sec),
                    body = "Brulion Compose Multiplatform · Blood core v${state.cryptoTcb.bloodVersion} · Rust crypto v${state.cryptoTcb.rustVersion} · ${MobileDestination.entries.size} views · ${MobileSettingsSection.entries.size} settings sections · ${MobileAuxiliaryView.entries.size} auxiliary views.",
                )
            }

            MobileSettingsSection.Android -> {
                InfoSectionCard(
                    title = BrulionMobileI18n.settingsSectionLabel(loc, sec),
                    body = "Android-only controls: exact alarm permission (SCHEDULE_EXACT_ALARM), notification permission (POST_NOTIFICATIONS), FLAG_SECURE=${state.shouldEnableFlagSecure}, and zero forbidden permissions (no CAMERA, RECORD_AUDIO, MODIFY_AUDIO_SETTINGS, or ACCESS_NETWORK_STATE).",
                )
            }

            else -> {
                InfoSectionCard(
                    title = BrulionMobileI18n.settingsSectionLabel(loc, sec),
                    body = "Canonical section '${sec.id}' synchronized with Brulion settings registry (persistence rev ${state.persistenceRev}).",
                )
            }
        }
    }
}

@Composable
private fun ToggleCard(
    title: String,
    subtitle: String,
    checked: Boolean,
    onToggle: () -> Unit,
) {
    val p = LocalBrulionPalette.current
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .defaultMinSize(minHeight = BrulionMobileMetrics.ComfortableTouchTarget)
            .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
            .background(p.layer2)
            .padding(horizontal = 14.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        Column(modifier = Modifier.weight(1f)) {
            Text(title, color = p.ink, style = MaterialTheme.typography.titleMedium)
            Text(subtitle, color = p.inkMuted, style = MaterialTheme.typography.labelMedium)
        }
        Switch(checked = checked, onCheckedChange = { onToggle() })
    }
}

@Composable
private fun TcbCard(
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
            .padding(14.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Text(BrulionMobileI18n.t(loc, "settings.tcb_title"), color = p.ink, style = MaterialTheme.typography.titleMedium)
        Text(
            state.cryptoTcb.detail,
            color = if (state.cryptoTcb.bloodFailClosedVerified && state.cryptoTcb.rustFfiAvailable) p.green else p.crimsonText,
            style = MaterialTheme.typography.labelMedium,
        )
        Text(
            "Core: libbrulion_blood v${state.cryptoTcb.bloodVersion} · Crypto: libbrulion_platform_ffi v${state.cryptoTcb.rustVersion}",
            color = p.inkFaint,
            style = MaterialTheme.typography.labelSmall,
        )
        CompactActionButton(label = BrulionMobileI18n.t(loc, "settings.verify_ffi"), primary = false) {
            controller.verifyCryptoTcb()
        }
    }
}

@Composable
private fun SettingsHostTestCard(
    title: String,
    body: String,
    commandLabel: String,
    onClick: () -> Unit,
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
        Text(body, color = p.inkMuted, style = MaterialTheme.typography.bodyMedium)
        CompactActionButton(label = commandLabel, primary = true, onClick = onClick)
    }
}

@Composable
private fun InfoSectionCard(
    title: String,
    body: String,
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
        Text(title, color = p.ink, style = MaterialTheme.typography.titleMedium)
        Text(body, color = p.inkMuted, style = MaterialTheme.typography.bodyMedium)
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun AppLockSettingsCard(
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
            .testTag("settings-app-lock-card"),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(BrulionMobileI18n.t(loc, "lock.app_lock"), color = p.ink, style = MaterialTheme.typography.titleMedium)
        Text(
            text = if (state.lockConfigured) {
                BrulionMobileI18n.t(loc, "lock.pin_configured")
            } else {
                BrulionMobileI18n.t(loc, "lock.pin_not_configured")
            },
            color = if (state.lockConfigured) p.green else p.inkMuted,
            style = MaterialTheme.typography.labelMedium,
        )
        if (state.lockConfigured) {
            MaskedInputField(
                value = state.lockConfigCurrentPin,
                onValueChange = controller::updateLockConfigCurrentPin,
                placeholder = BrulionMobileI18n.t(loc, "lock.current_pin_placeholder"),
                isError = state.lockError.isNotEmpty(),
                tag = "settings-lock-current-pin",
            )
        }
        MaskedInputField(
            value = state.lockConfigNewPin,
            onValueChange = controller::updateLockConfigNewPin,
            placeholder = BrulionMobileI18n.t(loc, "lock.new_pin_placeholder"),
            isError = state.lockError.isNotEmpty(),
            tag = "settings-lock-new-pin",
        )
        if (state.lockError.isNotEmpty()) {
            Text(state.lockError, color = p.crimsonText, style = MaterialTheme.typography.labelSmall)
        }
        FlowRow(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            CompactActionButton(label = BrulionMobileI18n.t(loc, "lock.configure_pin"), primary = true) {
                controller.configureAppLock()
            }
            CompactActionButton(label = BrulionMobileI18n.t(loc, "lock.lock_now"), primary = false) {
                controller.lockAppNow()
            }
            if (state.lockConfigured) {
                CompactActionButton(label = BrulionMobileI18n.t(loc, "lock.remove_pin"), primary = false) {
                    controller.configureAppLock(
                        newPassphrase = null,
                        currentPassphrase = state.lockConfigCurrentPin.takeIf { it.isNotEmpty() },
                        removePin = true,
                    )
                }
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun EncryptedNoteSettingsCard(
    controller: BrulionMobileController,
    state: MobileUiState,
) {
    val p = LocalBrulionPalette.current
    val loc = state.locale
    val activePath = state.activePage?.path.orEmpty()
    val stateLabel = when {
        !state.activeNoteEncrypted -> BrulionMobileI18n.t(loc, "e2ee.state_plaintext")
        state.activeNoteUnlocked -> BrulionMobileI18n.t(loc, "e2ee.state_encrypted_unlocked")
        else -> BrulionMobileI18n.t(loc, "e2ee.state_encrypted_locked")
    }
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusMd))
            .background(p.layer2)
            .padding(14.dp)
            .testTag("settings-e2ee-card"),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(BrulionMobileI18n.t(loc, "e2ee.title"), color = p.ink, style = MaterialTheme.typography.titleMedium)
        if (activePath.isBlank()) {
            Text(BrulionMobileI18n.t(loc, "e2ee.no_active_note"), color = p.inkMuted, style = MaterialTheme.typography.bodyMedium)
        } else {
            Text(
                "$activePath · $stateLabel (keys=${state.encryptionKeyringCount})",
                color = if (state.activeNoteEncrypted) p.amber else p.inkMuted,
                style = MaterialTheme.typography.labelMedium,
            )
            MaskedInputField(
                value = state.encryptionPasswordInput,
                onValueChange = controller::updateEncryptionPasswordInput,
                placeholder = BrulionMobileI18n.t(loc, "e2ee.password_placeholder"),
                isError = state.encryptionError.isNotEmpty(),
                tag = "settings-e2ee-password",
            )
            if (state.encryptionError.isNotEmpty()) {
                Text(state.encryptionError, color = p.crimsonText, style = MaterialTheme.typography.labelSmall)
            } else if (state.encryptionStatusMessage.isNotEmpty()) {
                Text(state.encryptionStatusMessage, color = p.green, style = MaterialTheme.typography.labelSmall)
            }
            FlowRow(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                if (!state.activeNoteEncrypted) {
                    CompactActionButton(label = BrulionMobileI18n.t(loc, "e2ee.encrypt_note"), primary = true) {
                        controller.encryptActiveNote()
                    }
                } else {
                    CompactActionButton(label = BrulionMobileI18n.t(loc, "e2ee.unlock_note"), primary = true) {
                        controller.unlockActiveNote()
                    }
                    CompactActionButton(label = BrulionMobileI18n.t(loc, "e2ee.lock_note"), primary = false) {
                        controller.lockActiveNote()
                    }
                }
                CompactActionButton(label = BrulionMobileI18n.t(loc, "e2ee.refresh_status"), primary = false) {
                    controller.refreshEncryptionStatus()
                }
            }
        }
    }
}

@Composable
private fun MaskedInputField(
    value: String,
    onValueChange: (String) -> Unit,
    placeholder: String,
    isError: Boolean,
    tag: String,
) {
    val p = LocalBrulionPalette.current
    Box(
        modifier = Modifier
            .fillMaxWidth()
            .defaultMinSize(minHeight = BrulionMobileMetrics.MinTouchTarget)
            .clip(RoundedCornerShape(BrulionMobileMetrics.RadiusSm))
            .background(p.layer3)
            .border(1.dp, if (isError) p.crimson else p.borderStrong, RoundedCornerShape(BrulionMobileMetrics.RadiusSm))
            .padding(horizontal = 12.dp, vertical = 10.dp),
        contentAlignment = Alignment.CenterStart,
    ) {
        if (value.isEmpty()) {
            Text(placeholder, color = p.inkFaint, style = MaterialTheme.typography.bodyMedium)
        }
        BasicTextField(
            value = value,
            onValueChange = onValueChange,
            singleLine = true,
            visualTransformation = PasswordVisualTransformation(),
            textStyle = MaterialTheme.typography.bodyMedium.copy(color = p.ink),
            cursorBrush = SolidColor(p.coral),
            modifier = Modifier
                .fillMaxWidth()
                .testTag(tag),
        )
    }
}
