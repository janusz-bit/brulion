import SwiftUI

/// Full 20-section Settings view covering every canonical `SettingsSectionId`.
/// Honestly labels `android` as Android-only on macOS and iOS.
struct SettingsView: View {
    @ObservedObject var viewModel: BrulionViewModel

    var body: some View {
        HStack(spacing: 0) {
            List(SettingsSectionId.allCases, selection: Binding<SettingsSectionId?>(
                get: { viewModel.selectedSettingsSection },
                set: { newValue in
                    if let newValue {
                        viewModel.selectSettingsSection(newValue)
                    }
                }
            )) { section in
                let localizedName = section.localizedTitle(for: viewModel.locale)
                let isSelected = viewModel.selectedSettingsSection == section
                HStack(spacing: 8) {
                    Label(localizedName, systemImage: section.systemImage)
                    if section.isAndroidOnly {
                        Spacer()
                        Text("Android")
                            .font(.caption2)
                            .foregroundStyle(viewModel.palette.fgMuted)
                    }
                }
                .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                .tag(section)
                .accessibilityLabel(
                    section.isAndroidOnly
                        ? "\(localizedName), \(viewModel.a11y(.settingsAndroidOnlySuffix))"
                        : localizedName
                )
                .accessibilityAddTraits(isSelected ? [.isSelected] : [])
                .accessibilityIdentifier(section.accessibilityIdentifier)
            }
            .frame(minWidth: 190, maxWidth: 230)
            .scrollContentBackground(.hidden)
            .background(viewModel.palette.bgPane)

            Divider()

            ScrollView {
                sectionDetail(viewModel.selectedSettingsSection)
                    .padding(20)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            .background(viewModel.palette.bg)
        }
        .background(viewModel.palette.bg)
    }

    @ViewBuilder
    private func sectionDetail(_ section: SettingsSectionId) -> some View {
        VStack(alignment: .leading, spacing: 14) {
            Text(section.localizedTitle(for: viewModel.locale))
                .font(.title2.weight(.bold))
                .foregroundStyle(viewModel.palette.fg)
                .accessibilityAddTraits(.isHeader)
                .accessibilityIdentifier("settings.detail.\(section.rawValue)")

            switch section {
            case .appearance:
                Toggle(
                    viewModel.a11y(.settingsDarkModeToggle),
                    isOn: Binding(
                        get: { viewModel.isDarkMode },
                        set: { viewModel.setTheme(isDark: $0) }
                    )
                )
                .accessibilityLabel(viewModel.a11y(.settingsDarkModeToggle))
                .accessibilityHint(viewModel.a11y(.hintToggleTheme))
                .accessibilityValue(viewModel.palette.surfaceName)
                .accessibilityIdentifier("settings.appearance.darkModeToggle")
                LabeledContent("Active Surface", value: viewModel.palette.surfaceName)
                LabeledContent("Accent", value: String(format: "#%06x", viewModel.palette.accentHex))

            case .editor:
                Toggle(viewModel.a11y(.settingsVimToggle), isOn: $viewModel.vimEnabled)
                    .accessibilityLabel(viewModel.a11y(.settingsVimToggle))
                    .accessibilityHint(viewModel.a11y(.hintToggleSwitch))
                    .accessibilityValue(viewModel.vimEnabled ? viewModel.a11y(.stateOn) : viewModel.a11y(.stateOff))
                    .accessibilityIdentifier("settings.editor.vimToggle")
                Button("Reset Vim State") { viewModel.resetVim() }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.settingsResetVimButton))
                    .accessibilityIdentifier("settings.editor.resetVimButton")
                VStack(alignment: .leading, spacing: 6) {
                    LabeledContent("Vim Mode", value: viewModel.vimStatus.mode)
                    LabeledContent("Cursor", value: "L\(viewModel.vimStatus.cursorLine + 1):C\(viewModel.vimStatus.cursorCol + 1)")
                    LabeledContent("Buffer Lines", value: "\(viewModel.vimStatus.lineCount)")
                    if !viewModel.vimStatus.registerText.isEmpty {
                        LabeledContent("Register", value: viewModel.vimStatus.registerText)
                    }
                    if !viewModel.vimStatus.commandOut.isEmpty {
                        LabeledContent("Last Output", value: viewModel.vimStatus.commandOut)
                    }
                }
                .padding(12)
                .background(viewModel.palette.bgPane)
                .clipShape(RoundedRectangle(cornerRadius: 8))
                .accessibilityIdentifier("settings.editor.vimSummary")

            case .layout:
                Toggle(
                    viewModel.a11y(.settingsSidebarToggle),
                    isOn: Binding(
                        get: { viewModel.showSidebar },
                        set: { _ in viewModel.toggleSidebar() }
                    )
                )
                .accessibilityLabel(viewModel.a11y(.settingsSidebarToggle))
                .accessibilityHint(viewModel.a11y(.hintToggleSwitch))
                .accessibilityValue(viewModel.showSidebar ? viewModel.a11y(.stateOn) : viewModel.a11y(.stateOff))
                .accessibilityIdentifier("settings.layout.sidebarToggle")
                Toggle(
                    viewModel.a11y(.settingsInspectorToggle),
                    isOn: Binding(
                        get: { viewModel.showInspector },
                        set: { _ in viewModel.toggleInspector() }
                    )
                )
                .accessibilityLabel(viewModel.a11y(.settingsInspectorToggle))
                .accessibilityHint(viewModel.a11y(.hintToggleSwitch))
                .accessibilityValue(viewModel.showInspector ? viewModel.a11y(.stateOn) : viewModel.a11y(.stateOff))
                .accessibilityIdentifier("settings.layout.inspectorToggle")
                Toggle(
                    viewModel.a11y(.settingsFocusModeToggle),
                    isOn: Binding(
                        get: { viewModel.focusMode },
                        set: { viewModel.setFocusMode($0) }
                    )
                )
                .accessibilityLabel(viewModel.a11y(.settingsFocusModeToggle))
                .accessibilityHint(viewModel.a11y(.hintToggleSwitch))
                .accessibilityValue(viewModel.focusMode ? viewModel.a11y(.stateOn) : viewModel.a11y(.stateOff))
                .accessibilityIdentifier("settings.layout.focusModeToggle")

            case .shortcuts:
                VStack(alignment: .leading, spacing: 8) {
                    LabeledContent("Quick Switcher / Palette", value: "Cmd+K")
                    LabeledContent("New Note", value: "Cmd+N")
                    LabeledContent("Save Active Note", value: "Cmd+S")
                    LabeledContent("Search", value: "Cmd+Shift+F")
                    LabeledContent("Focus Mode", value: "Cmd+Shift+L")
                    LabeledContent("Today's Journal", value: "Cmd+J")
                    LabeledContent("Toggle Nocny 2 / Papier 2", value: "Cmd+Shift+T")
                }

            case .language:
                Picker(
                    viewModel.a11y(.settingsLanguagePicker),
                    selection: Binding(
                        get: { viewModel.locale },
                        set: { viewModel.setLocale($0) }
                    )
                ) {
                    ForEach(BrulionLocale.allCases) { loc in
                        Text(loc.nativeLabel).tag(loc)
                    }
                }
                .accessibilityLabel(viewModel.a11y(.settingsLanguagePicker))
                .accessibilityValue(viewModel.locale.nativeLabel)
                .accessibilityIdentifier("settings.language.picker")
                LabeledContent("CLDR Plural Preview", value: viewModel.polishPluralSample)
                Text("Supports full Polish UTF-8 diacritics: ąćęłńóśźż.")
                    .font(.caption)
                    .foregroundStyle(viewModel.palette.fgMuted)

            case .vault:
                LabeledContent("Vault Path", value: viewModel.vaultPath)
                LabeledContent("Persistence Rev", value: "\(viewModel.persistenceRev)")
                Button("Open StartView") { viewModel.openAuxiliary(.startView) }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.settingsOpenStartViewButton))
                    .accessibilityHint(viewModel.a11y(.hintOpenAuxiliary))
                    .accessibilityIdentifier("settings.vault.openStartView")

            case .sync:
                Button("Save Syncthing Config") {
                    _ = viewModel.saveSyncConfig(enabled: true, provider: "syncthing")
                }
                .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                .accessibilityLabel(viewModel.a11y(.settingsSaveSyncthingButton))
                .accessibilityIdentifier("settings.sync.saveSyncthing")
                Text("Local sync config uses native Blood commands; remote sync endpoints require TLS (`host_tls_required`).")
                    .font(.caption)
                    .foregroundStyle(viewModel.palette.fgMuted)

            case .ai:
                Button("Test AI Runtime") {
                    _ = viewModel.sendAiMessage(prompt: "Hello")
                }
                .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                .accessibilityLabel(viewModel.a11y(.settingsTestAiRuntimeButton))
                .accessibilityIdentifier("settings.ai.testRuntime")
                Text("Remote/local LLM inference requires an attached host runtime (`host_runtime_required`).")
                    .font(.caption)
                    .foregroundStyle(viewModel.palette.fgMuted)

            case .media:
                Button("Open DrawingBoard") { viewModel.openAuxiliary(.drawingBoard) }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.settingsOpenDrawingBoardButton))
                    .accessibilityHint(viewModel.a11y(.hintOpenAuxiliary))
                    .accessibilityIdentifier("settings.media.openDrawingBoard")
                Button("Open ScanView") { viewModel.openAuxiliary(.scanView) }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.settingsOpenScanViewButton))
                    .accessibilityHint(viewModel.a11y(.hintOpenAuxiliary))
                    .accessibilityIdentifier("settings.media.openScanView")

            case .security:
                LabeledContent("Crypto TCB", value: viewModel.cryptoTcbVerified ? "Rust FFI Verified" : "Unverified / Locked")
                LabeledContent("App Locked", value: viewModel.appLocked ? "Yes (redacted)" : "No")
                HStack(spacing: 10) {
                    Button("Verify Rust TCB") { viewModel.verifyCryptoTcb() }
                        .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                        .accessibilityLabel(viewModel.a11y(.settingsVerifyTcbButton))
                        .accessibilityIdentifier("settings.security.verifyTcb")
                    Button(viewModel.appLocked ? viewModel.a11y(.settingsUnlockAppButton) : viewModel.a11y(.settingsLockAppButton)) {
                        if viewModel.appLocked { viewModel.unlockApp() } else { viewModel.lockApp() }
                    }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.appLocked ? viewModel.a11y(.settingsUnlockAppButton) : viewModel.a11y(.settingsLockAppButton))
                    .accessibilityHint(viewModel.a11y(.hintAppLockToggle))
                    .accessibilityValue(viewModel.appLocked ? viewModel.a11y(.stateOn) : viewModel.a11y(.stateOff))
                    .accessibilityIdentifier("settings.security.toggleLock")
                }

            case .reminders:
                Button("Refresh Reminders Status") { viewModel.fetchRemindersStatus() }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.settingsRefreshRemindersButton))
                    .accessibilityIdentifier("settings.reminders.refreshButton")
                VStack(alignment: .leading, spacing: 6) {
                    LabeledContent("Dismissed Reminders", value: "\(viewModel.remindersStatus.dismissedCount)")
                    LabeledContent("CalDAV Events", value: "\(viewModel.remindersStatus.caldavEventCount)")
                    if let msg = viewModel.remindersStatus.statusMessage, !msg.isEmpty {
                        LabeledContent("Status", value: msg)
                    }
                }
                .padding(12)
                .background(viewModel.palette.bgPane)
                .clipShape(RoundedRectangle(cornerRadius: 8))
                .accessibilityIdentifier("settings.reminders.statusSummary")
                Text("When App Lock is enabled, `reminders_next_due` redacts titles and bodies to prevent lock-screen leaks.")
                    .font(.caption)
                    .foregroundStyle(viewModel.palette.fgMuted)

            case .backups:
                Button("Open BackupsView") { viewModel.openAuxiliary(.backupsView) }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.settingsOpenBackupsButton))
                    .accessibilityHint(viewModel.a11y(.hintOpenAuxiliary))
                    .accessibilityIdentifier("settings.backups.openBackupsView")
                Button("Create Backup Now") { viewModel.createBackup() }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.settingsCreateBackupButton))
                    .accessibilityIdentifier("settings.backups.createBackupButton")

            case .system:
                LabeledContent("C-ABI Version", value: "\(BrulionFFIBridge.abiVersion())")
                LabeledContent("Persistence Rev", value: "\(viewModel.persistenceRev)")
                LabeledContent("Window Holds", value: "\(viewModel.windowHoldCount)")
                Button("Open LogsView") { viewModel.openAuxiliary(.logsView) }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.settingsOpenLogsButton))
                    .accessibilityHint(viewModel.a11y(.hintOpenAuxiliary))
                    .accessibilityIdentifier("settings.system.openLogsView")

            case .about:
                Text("Brulion Apple SwiftUI Shell")
                    .font(.headline)
                Text("Pure Swift 5.10 / SwiftUI shell over the 13-symbol `libbrulion_blood.a` C11 ABI covering 21 destinations, 6 auxiliary views, and 20 settings sections.")
                    .font(.body)
                    .foregroundStyle(viewModel.palette.fgMuted)

            case .integrations:
                Button("Test GitHub Sync (TLS Boundary)") {
                    _ = viewModel.triggerGitHubSync()
                }
                .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                .accessibilityLabel(viewModel.a11y(.settingsTestGitHubSyncButton))
                .accessibilityIdentifier("settings.integrations.githubSync")
                Text("GitHub sync fails closed with `host_tls_required` until an audited TLS adapter is linked.")
                    .font(.caption)
                    .foregroundStyle(viewModel.palette.fgMuted)

            case .automation:
                Button("Test Webhook Trigger (TLS Boundary)") {
                    _ = viewModel.triggerWebhookTest()
                }
                .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                .accessibilityLabel(viewModel.a11y(.settingsTestWebhookButton))
                .accessibilityIdentifier("settings.automation.webhookTest")
                Text("Outbound webhooks require an audited TLS transport adapter (`host_tls_required`).")
                    .font(.caption)
                    .foregroundStyle(viewModel.palette.fgMuted)

            case .io:
                Button("Load Export/Import Formats") { viewModel.refreshIoFormats() }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.settingsLoadIoFormatsButton))
                    .accessibilityIdentifier("settings.io.loadFormatsButton")
                if let err = viewModel.ioFormatsError {
                    BrulionDomainStatusCard(icon: "exclamationmark.triangle", message: err, isError: true, palette: viewModel.palette)
                } else if viewModel.ioFormats.isEmpty {
                    BrulionDomainStatusCard(icon: "square.and.arrow.up.on.square", message: viewModel.a11y(.emptyStateNoItems), isError: false, palette: viewModel.palette)
                } else {
                    VStack(alignment: .leading, spacing: 8) {
                        ForEach(viewModel.ioFormats) { fmt in
                            HStack(spacing: 10) {
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(fmt.name)
                                        .font(.subheadline.weight(.medium))
                                        .foregroundStyle(viewModel.palette.fg)
                                    Text(fmt.extensions.joined(separator: ", "))
                                        .font(.caption2.monospaced())
                                        .foregroundStyle(viewModel.palette.fgFaint)
                                }
                                Spacer()
                                if fmt.canImport {
                                    Text("Import")
                                        .font(.caption2.weight(.semibold))
                                        .foregroundStyle(viewModel.palette.info)
                                        .padding(.horizontal, 6)
                                        .padding(.vertical, 2)
                                        .background(viewModel.palette.info.opacity(0.14))
                                        .clipShape(Capsule())
                                }
                                if fmt.canExport {
                                    Text("Export")
                                        .font(.caption2.weight(.semibold))
                                        .foregroundStyle(viewModel.palette.success)
                                        .padding(.horizontal, 6)
                                        .padding(.vertical, 2)
                                        .background(viewModel.palette.success.opacity(0.14))
                                        .clipShape(Capsule())
                                }
                            }
                            .padding(10)
                            .background(viewModel.palette.bgPane)
                            .clipShape(RoundedRectangle(cornerRadius: 8))
                        }
                    }
                    .accessibilityIdentifier("settings.io.formatsList")
                }

            case .publish:
                Text("Encrypted publishing executes strictly through audited Rust crypto (`delegate_rust_ffi`).")
                    .font(.body)
                    .foregroundStyle(viewModel.palette.fgMuted)

            case .extensions:
                Button("Open Extensions View") { viewModel.navigate(to: .extensions) }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.settingsOpenExtensionsButton))
                    .accessibilityIdentifier("settings.extensions.openViewButton")
                Text("Luau/WASM extensions run inside a sandboxed host VM runtime.")
                    .font(.caption)
                    .foregroundStyle(viewModel.palette.fgMuted)

            case .android:
                HStack(alignment: .top, spacing: 10) {
                    Image(systemName: "info.circle.fill")
                        .foregroundStyle(viewModel.palette.warning)
                    Text(section.platformSupportNote ?? viewModel.a11y(.settingsAndroidOnlyNotice))
                        .font(.body)
                        .foregroundStyle(viewModel.palette.fg)
                }
                .padding(12)
                .background(viewModel.palette.warning.opacity(0.14))
                .clipShape(RoundedRectangle(cornerRadius: 8))
                .accessibilityElement(children: .combine)
                .accessibilityLabel(viewModel.a11y(.settingsAndroidOnlyNotice))
                .accessibilityIdentifier("settings.android.unsupportedNotice")
            }
        }
    }
}
