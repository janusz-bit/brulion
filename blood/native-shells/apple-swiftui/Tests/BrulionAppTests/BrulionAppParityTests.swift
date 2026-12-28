import XCTest
@testable import BrulionApp

final class BrulionAppParityTests: XCTestCase {
    func testAll21CanonicalDestinationsPresentAndUnique() {
        let expected: [String] = [
            "journal", "calendar", "tasks", "flashcards", "habits", "gym",
            "canvas", "bases", "allPages", "tags", "graph", "search",
            "attachments", "agents", "projects", "extensions", "extension",
            "settings", "page", "pdf", "webViewer",
        ]
        let actual = DestinationKind.allCases.map(\.rawValue)
        XCTAssertEqual(actual.count, 21)
        XCTAssertEqual(Set(actual), Set(expected))
        for dest in DestinationKind.allCases {
            XCTAssertFalse(dest.i18nKey.isEmpty)
            XCTAssertFalse(dest.systemImage.isEmpty)
            XCTAssertFalse(dest.backingMethod.isEmpty)
            XCTAssertTrue(dest.accessibilityIdentifier.hasPrefix("nav."))
        }
        XCTAssertEqual(DestinationKind.primaryPhoneTabs.count, 5)
    }

    func testAll20SettingsSectionsAndHonestAndroidOnlyFlag() {
        let expected: [String] = [
            "appearance", "editor", "layout", "shortcuts", "language",
            "vault", "sync", "ai", "media", "security", "reminders",
            "backups", "system", "about", "integrations", "automation",
            "io", "publish", "extensions", "android",
        ]
        let actual = SettingsSectionId.allCases.map(\.rawValue)
        XCTAssertEqual(actual.count, 20)
        XCTAssertEqual(Set(actual), Set(expected))
        XCTAssertTrue(SettingsSectionId.android.isAndroidOnly)
        XCTAssertNotNil(SettingsSectionId.android.platformSupportNote)
        for section in SettingsSectionId.allCases where section != .android {
            XCTAssertFalse(section.isAndroidOnly)
            XCTAssertTrue(section.accessibilityIdentifier.hasPrefix("settings."))
        }
    }

    func testAll6AuxiliaryViewsRegistered() {
        let expected: [String] = [
            "StartView", "IntroView", "DrawingBoard",
            "ScanView", "BackupsView", "LogsView",
        ]
        let actual = AuxiliaryViewKind.allCases.map(\.rawValue)
        XCTAssertEqual(actual.count, 6)
        XCTAssertEqual(Set(actual), Set(expected))
        for aux in AuxiliaryViewKind.allCases {
            XCTAssertFalse(aux.backingOperation.isEmpty)
            XCTAssertTrue(aux.accessibilityIdentifier.hasPrefix("aux."))
        }
    }

    func testDesignTokenParityAndTouchTargets() {
        XCTAssertEqual(BrulionPalette.nocny2.surfaceName, "nocny2")
        XCTAssertEqual(BrulionPalette.nocny2.bgHex, 0x000000)
        XCTAssertEqual(BrulionPalette.nocny2.accentHex, 0xff7a66)
        XCTAssertEqual(BrulionPalette.papier2.surfaceName, "papier2")
        XCTAssertEqual(BrulionPalette.papier2.bgHex, 0xfbfcfd)
        XCTAssertEqual(BrulionPalette.papier2.accentHex, 0xb8461c)
        XCTAssertGreaterThanOrEqual(BrulionLayoutMetrics.minTouchTarget, 44)
    }

    func testJsonEscapingPreservesPolishUtf8() {
        let raw = "Zażółć gęślą jaźń — ąćęłńóśźż \"Łódź\"\nWiersz\\2"
        let escaped = BrulionFFIBridge.jsonEscape(raw)
        XCTAssertTrue(escaped.contains("ąćęłńóśźż"))
        XCTAssertTrue(escaped.contains("\\\"Łódź\\\""))
        XCTAssertTrue(escaped.contains("\\n"))
        XCTAssertTrue(escaped.contains("\\\\2"))
    }

    func testHostBoundaryClassificationFailsClosed() {
        let delegateResp = BrulionRpcResponse(
            status: .rpcError,
            json: "{\"error_code\":\"delegate_rust_ffi\"}"
        )
        XCTAssertEqual(
            BrulionBoundaryOutcome.classify(delegateResp),
            .delegateRustFfi(rawJson: delegateResp.json)
        )
        XCTAssertTrue(BrulionFFIBridge.isFailClosedCryptoResponse(delegateResp))

        let tlsResp = BrulionRpcResponse(
            status: .rpcError,
            json: "{\"ok\":false,\"error_code\":\"host_tls_required\"}"
        )
        XCTAssertEqual(
            BrulionBoundaryOutcome.classify(tlsResp),
            .hostTlsRequired(rawJson: tlsResp.json)
        )
        XCTAssertFalse(BrulionBoundaryOutcome.classify(tlsResp).isSuccess)

        let runtimeResp = BrulionRpcResponse(
            status: .rpcError,
            json: "{\"ok\":false,\"error_code\":\"host_runtime_required\"}"
        )
        XCTAssertEqual(
            BrulionBoundaryOutcome.classify(runtimeResp),
            .hostRuntimeRequired(rawJson: runtimeResp.json)
        )
        XCTAssertFalse(BrulionBoundaryOutcome.classify(runtimeResp).isSuccess)
    }

    func testQuitDecisionParsingWithPolishDirtyPath() {
        let allowed = QuitDecision.parse(replyJson: "{\"ok\":true,\"action\":\"window_request_close\",\"result_json\":\"\\\"Allowed\\\"\"}")
        XCTAssertEqual(allowed, .allowed)

        let blockedJson = "{\"ok\":true,\"action\":\"window_request_close\",\"result_json\":\"{\\\"NeedsConfirmation\\\":{\\\"dirty_paths\\\":[\\\"Łódź.md\\\"]}}\"}"
        let blocked = QuitDecision.parse(replyJson: blockedJson)
        XCTAssertEqual(blocked, .needsConfirmation(dirtyPaths: ["Łódź.md"]))
    }

    func testLockedReminderRedaction() {
        let unlocked = ReminderDisplayItem.redactedIfLocked(
            id: "r1",
            title: "Tajne hasło",
            body: "PIN 1234",
            dueEpochSec: 100,
            appLocked: false
        )
        XCTAssertFalse(unlocked.redacted)
        XCTAssertEqual(unlocked.title, "Tajne hasło")
        XCTAssertEqual(unlocked.body, "PIN 1234")

        let locked = ReminderDisplayItem.redactedIfLocked(
            id: "r1",
            title: "Tajne hasło",
            body: "PIN 1234",
            dueEpochSec: 100,
            appLocked: true
        )
        XCTAssertTrue(locked.redacted)
        XCTAssertEqual(locked.title, "Locked")
        XCTAssertEqual(locked.body, "")
    }

    @MainActor
    func testDrawingBoardStrokeOperations() {
        let vm = BrulionViewModel(bridge: nil, autoBootstrap: false)
        XCTAssertTrue(vm.drawingStrokes.isEmpty)
        vm.addDrawingStroke(DrawingStroke(points: [CGPoint(x: 1, y: 2), CGPoint(x: 10, y: 20)]))
        XCTAssertEqual(vm.drawingStrokes.count, 1)
        vm.undoDrawingStroke()
        XCTAssertTrue(vm.drawingStrokes.isEmpty)
        vm.addDrawingStroke(DrawingStroke(points: [CGPoint(x: 0, y: 0)]))
        vm.clearDrawingStrokes()
        XCTAssertTrue(vm.drawingStrokes.isEmpty)
    }

    @MainActor
    func testLiveBloodSessionParityAndOrchestration() throws {
        let vm = BrulionViewModel(bridge: nil, autoBootstrap: false)
        vm.bootstrap(vaultPath: "/brulion-apple-tests")
        XCTAssertTrue(vm.isBridgeConnected)

        // Fail-closed Rust Crypto TCB
        XCTAssertTrue(vm.cryptoTcbVerified)
        vm.verifyCryptoTcb()
        XCTAssertTrue(vm.cryptoTcbVerified)

        // Polish UTF-8 note round-trip & Vim mode
        vm.createNewNote(title: "Łódź", content: "# Łódź\nZażółć gęślą jaźń\nDruga linia")
        vm.feedVimKeys("jdd")
        XCTAssertTrue(vm.activePageId.contains("Łódź"))

        // Host commands: native CRUD + fail-closed TLS & runtime boundaries
        XCTAssertTrue(vm.saveSyncConfig(enabled: true, provider: "syncthing").isSuccess)
        if case .hostTlsRequired = vm.triggerGitHubSync() {
            // Expected fail-closed TLS boundary
        } else {
            XCTFail("github_sync_now must fail closed with host_tls_required")
        }
        if case .hostRuntimeRequired = vm.sendAiMessage(prompt: "Test") {
            // Expected fail-closed runtime boundary
        } else {
            XCTFail("ai_send_message must fail closed with host_runtime_required")
        }
        if case .hostRuntimeRequired = vm.runDocumentScanToPdf() {
            // Expected fail-closed runtime boundary
        } else {
            XCTFail("docscan_to_pdf must fail closed with host_runtime_required")
        }

        // Multi-window hold isolation (`window_hold` / `window_release` / `window_request_close`)
        _ = vm.holdWindow(windowId: "main", reason: "unsaved", dirtyPath: "Łódź.md")
        XCTAssertEqual(vm.requestWindowClose(windowId: "secondary", forceDiscard: false), .allowed)
        XCTAssertEqual(
            vm.requestWindowClose(windowId: "main", forceDiscard: false),
            .needsConfirmation(dirtyPaths: ["Łódź.md"])
        )
        _ = vm.releaseWindow(windowId: "main")
        XCTAssertEqual(vm.requestWindowClose(windowId: "main", forceDiscard: false), .allowed)

        // Agent streaming & FIFO queue (`agent_stream_*`)
        let started = vm.agentStartOrQueue(threadId: "t1", prompt: "First")
        XCTAssertTrue(started.contains("First"))
        let delta = vm.agentAppendDelta(threadId: "t1", delta: " chunk")
        XCTAssertTrue(delta.contains("chunk"))
        let queued = vm.agentEnqueue(threadId: "t1", prompt: "Second FIFO")
        XCTAssertTrue(queued.contains("Second FIFO"))
        let finished = vm.agentFinishTurn(threadId: "t1")
        XCTAssertTrue(finished.contains("Second FIFO"))
        let canceled = vm.agentCancelTurn(threadId: "t1")
        XCTAssertFalse(canceled.isEmpty)

        // Locked reminder redaction (`reminders_*`)
        _ = vm.reconcileReminders(
            itemsJson: "[{\"id\":\"r1\",\"source\":\"vault\",\"title\":\"Tajne hasło\",\"body\":\"PIN 1234\",\"due_epoch_sec\":100,\"snoozed_until_sec\":0,\"dismissed\":false,\"redacted\":false}]"
        )
        vm.lockApp()
        let nextLocked = vm.nextDueReminder(nowEpochSec: 200)
        XCTAssertTrue(nextLocked.contains("Locked"))
        XCTAssertFalse(nextLocked.contains("Tajne hasło"))
        XCTAssertFalse(nextLocked.contains("PIN 1234"))
        vm.unlockApp()

        // EN / PL / DE i18n with Polish CLDR plurals
        vm.setLocale(.pl)
        XCTAssertEqual(vm.translate(key: "count.tasks", count: 23), "23 zadania")
        XCTAssertEqual(vm.translate(key: "count.tasks", count: 5), "5 zadań")
        vm.setLocale(.de)
        XCTAssertFalse(vm.translate(key: "nav.settings").isEmpty)
        vm.setLocale(.en)
        XCTAssertFalse(vm.translate(key: "nav.journal").isEmpty)

        // All 21 destinations, 20 settings sections, and 6 auxiliary views selectable
        for dest in DestinationKind.allCases {
            vm.navigate(to: dest)
            XCTAssertEqual(vm.selectedDestination, dest)
        }
        for section in SettingsSectionId.allCases {
            vm.selectSettingsSection(section)
            XCTAssertEqual(vm.selectedSettingsSection, section)
        }
        for aux in AuxiliaryViewKind.allCases {
            vm.openAuxiliary(aux)
            XCTAssertEqual(vm.activeAuxiliaryView, aux)
            vm.closeAuxiliary()
            XCTAssertNil(vm.activeAuxiliaryView)
        }
    }
}
