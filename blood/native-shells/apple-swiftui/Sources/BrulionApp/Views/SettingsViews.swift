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
                HStack(spacing: 8) {
                    Label(section.title, systemImage: section.systemImage)
                    if section.isAndroidOnly {
                        Spacer()
                        Text("Android")
                            .font(.caption2)
                            .foregroundStyle(viewModel.palette.fgMuted)
                    }
                }
                .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                .tag(section)
                .accessibilityLabel(section.isAndroidOnly ? "\(section.title), Android only" : section.title)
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
            Text(section.title)
                .font(.title2.weight(.bold))
                .foregroundStyle(viewModel.palette.fg)
                .accessibilityIdentifier("settings.detail.\(section.rawValue)")

            switch section {
            case .appearance:
                Toggle(
                    "Nocny 2 Dark Theme",
                    isOn: Binding(
                        get: { viewModel.isDarkMode },
                        set: { viewModel.setTheme(isDark: $0) }
                    )
                )
                .accessibilityIdentifier("settings.appearance.darkModeToggle")
                LabeledContent("Active Surface", value: viewModel.palette.surfaceName)
                LabeledContent("Accent", value: String(format: "#%06x", viewModel.palette.accentHex))

            case .editor:
                Toggle("Vim Mode (vim.feed)", isOn: $viewModel.vimEnabled)
                    .accessibilityIdentifier("settings.editor.vimToggle")
                Button("Reset Vim State") { viewModel.resetVim() }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                Text(viewModel.vimOutputJson)
                    .font(.caption.monospaced())
                    .foregroundStyle(viewModel.palette.fgMuted)

            case .layout:
                Toggle(
                    "Show Sidebar",
                    isOn: Binding(
                        get: { viewModel.showSidebar },
                        set: { _ in viewModel.toggleSidebar() }
                    )
                )
                Toggle(
                    "Show Inspector",
                    isOn: Binding(
                        get: { viewModel.showInspector },
                        set: { _ in viewModel.toggleInspector() }
                    )
                )
                Toggle(
                    "Focus Mode",
                    isOn: Binding(
                        get: { viewModel.focusMode },
                        set: { viewModel.setFocusMode($0) }
                    )
                )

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
                    "Interface Language",
                    selection: Binding(
                        get: { viewModel.locale },
                        set: { viewModel.setLocale($0) }
                    )
                ) {
                    ForEach(BrulionLocale.allCases) { loc in
                        Text(loc.nativeLabel).tag(loc)
                    }
                }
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

            case .sync:
                Button("Save Syncthing Config") {
                    _ = viewModel.saveSyncConfig(enabled: true, provider: "syncthing")
                }
                .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                .accessibilityIdentifier("settings.sync.saveSyncthing")
                Text("Local sync config uses native Blood commands; remote sync endpoints require TLS (`host_tls_required`).")
                    .font(.caption)
                    .foregroundStyle(viewModel.palette.fgMuted)

            case .ai:
                Button("Test AI Runtime") {
                    _ = viewModel.sendAiMessage(prompt: "Hello")
                }
                .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                .accessibilityIdentifier("settings.ai.testRuntime")
                Text("Remote/local LLM inference requires an attached host runtime (`host_runtime_required`).")
                    .font(.caption)
                    .foregroundStyle(viewModel.palette.fgMuted)

            case .media:
                Button("Open DrawingBoard") { viewModel.openAuxiliary(.drawingBoard) }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                Button("Open ScanView") { viewModel.openAuxiliary(.scanView) }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)

            case .security:
                LabeledContent("Crypto TCB", value: viewModel.cryptoTcbVerified ? "Rust FFI Verified" : "Unverified / Locked")
                LabeledContent("App Locked", value: viewModel.appLocked ? "Yes (redacted)" : "No")
                HStack(spacing: 10) {
                    Button("Verify Rust TCB") { viewModel.verifyCryptoTcb() }
                        .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                        .accessibilityIdentifier("settings.security.verifyTcb")
                    Button(viewModel.appLocked ? "Unlock App" : "Lock App") {
                        if viewModel.appLocked { viewModel.unlockApp() } else { viewModel.lockApp() }
                    }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityIdentifier("settings.security.toggleLock")
                }

            case .reminders:
                Button("Refresh Reminders Status") { viewModel.fetchRemindersStatus() }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                Text(viewModel.remindersStatusJson)
                    .font(.caption.monospaced())
                    .foregroundStyle(viewModel.palette.fgMuted)
                Text("When App Lock is enabled, `reminders_next_due` redacts titles and bodies to prevent lock-screen leaks.")
                    .font(.caption)
                    .foregroundStyle(viewModel.palette.fgMuted)

            case .backups:
                Button("Open BackupsView") { viewModel.openAuxiliary(.backupsView) }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                Button("Create Backup Now") { viewModel.createBackup() }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)

            case .system:
                LabeledContent("C-ABI Version", value: "\(BrulionFFIBridge.abiVersion())")
                LabeledContent("Persistence Rev", value: "\(viewModel.persistenceRev)")
                LabeledContent("Window Holds", value: "\(viewModel.windowHoldCount)")
                Button("Open LogsView") { viewModel.openAuxiliary(.logsView) }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)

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
                .accessibilityIdentifier("settings.integrations.githubSync")
                Text("GitHub sync fails closed with `host_tls_required` until an audited TLS adapter is linked.")
                    .font(.caption)
                    .foregroundStyle(viewModel.palette.fgMuted)

            case .automation:
                Button("Test Webhook Trigger (TLS Boundary)") {
                    _ = viewModel.triggerWebhookTest()
                }
                .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                .accessibilityIdentifier("settings.automation.webhookTest")
                Text("Outbound webhooks require an audited TLS transport adapter (`host_tls_required`).")
                    .font(.caption)
                    .foregroundStyle(viewModel.palette.fgMuted)

            case .io:
                Button("Load Export/Import Formats") { viewModel.refreshIoFormats() }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                Text(viewModel.ioFormatsJson)
                    .font(.caption.monospaced())
                    .foregroundStyle(viewModel.palette.fgMuted)

            case .publish:
                Text("Encrypted publishing executes strictly through audited Rust crypto (`delegate_rust_ffi`).")
                    .font(.body)
                    .foregroundStyle(viewModel.palette.fgMuted)

            case .extensions:
                Button("Open Extensions View") { viewModel.navigate(to: .extensions) }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                Text("Luau/WASM extensions run inside a sandboxed host VM runtime.")
                    .font(.caption)
                    .foregroundStyle(viewModel.palette.fgMuted)

            case .android:
                HStack(alignment: .top, spacing: 10) {
                    Image(systemName: "info.circle.fill")
                        .foregroundStyle(viewModel.palette.warning)
                    Text(section.platformSupportNote ?? "Android-only section.")
                        .font(.body)
                        .foregroundStyle(viewModel.palette.fg)
                }
                .padding(12)
                .background(viewModel.palette.warning.opacity(0.14))
                .clipShape(RoundedRectangle(cornerRadius: 8))
                .accessibilityIdentifier("settings.android.unsupportedNotice")
            }
        }
    }
}
