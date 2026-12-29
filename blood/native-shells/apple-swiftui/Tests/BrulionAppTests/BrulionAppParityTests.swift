import Foundation
import XCTest
@testable import BrulionApp

final class BrulionAppParityTests: XCTestCase {
    private static let all12CryptoMethods: [String] = [
        "encryption.status",
        "encryption.unlockNote",
        "encryption.lockNote",
        "encryption.encryptNote",
        "encryption.decryptNotePermanently",
        "encryption.encryptInline",
        "encryption.decryptInline",
        "lock.status",
        "lock.unlock",
        "lock.lock",
        "lock.configure",
        "lock.activity",
    ]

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
    func testDrawingBoardSaveRoundTripsCanonicalSchemaAndRejectsInvalidInputs() throws {
        struct DrawingPointDto: Decodable {
            let x: Double
            let y: Double
            let pressure: Double
        }
        struct DrawingElementDto: Decodable {
            let id: String
            let kind: String
            let x: Double
            let y: Double
            let width: Double
            let height: Double
            let points: [DrawingPointDto]
            let stroke_color: String
            let background_color: String
            let stroke_width: Double
            let opacity: Int
        }
        struct DrawingDocDto: Decodable {
            let version: Int
            let background: String
            let elements: [DrawingElementDto]
        }

        let bridge = try BrulionFFIBridge.openMemory()
        defer { bridge.close() }
        let created = try bridge.rpc(
            method: "vault.create",
            paramsJson: "{\"path\":\"/brulion-drawing-test\"}"
        )
        XCTAssertTrue(created.contains("\"open\":true"))

        let vm = BrulionViewModel(bridge: bridge, autoBootstrap: false)
        vm.isDarkMode = true

        // Include an empty stroke (must be skipped) plus 2 strokes with distinct colors,
        // widths, and fractional coordinates (stroke 2 uses reversed direction p1 < p0).
        vm.addDrawingStroke(DrawingStroke(points: []))
        vm.addDrawingStroke(DrawingStroke(
            points: [
                CGPoint(x: 20.25, y: 20.5),
                CGPoint(x: 90.75, y: 60.125),
                CGPoint(x: 140.5, y: 45.25),
            ],
            colorHex: 0xff7a66,
            lineWidth: 3.25
        ))
        vm.addDrawingStroke(DrawingStroke(
            points: [
                CGPoint(x: 200.5, y: 110.75),
                CGPoint(x: 160.25, y: 80.5),
            ],
            colorHex: 0x0087ff,
            lineWidth: 5.5
        ))

        vm.saveDrawing()
        XCTAssertTrue(
            vm.drawingSaveStatus.contains("Saved 2 stroke(s) (5 pts)"),
            "Expected saved stroke/point status, got: \(vm.drawingSaveStatus)"
        )
        XCTAssertTrue(
            vm.drawingSaveStatus.contains("Drawings/Sketch.drawing.json"),
            "Expected canonical .drawing.json default path, got: \(vm.drawingSaveStatus)"
        )

        let readJson = try bridge.rpc(
            method: "drawing.read",
            paramsJson: "{\"path\":\"Drawings/Sketch.drawing.json\"}"
        )
        let readData = try XCTUnwrap(readJson.data(using: .utf8))
        let doc = try JSONDecoder().decode(DrawingDocDto.self, from: readData)
        XCTAssertEqual(doc.version, 1)
        XCTAssertEqual(doc.background, "#141417")
        XCTAssertEqual(doc.elements.count, 2)

        let el1 = doc.elements[0]
        XCTAssertEqual(el1.id, "stroke-1")
        XCTAssertEqual(el1.kind, "Freedraw")
        XCTAssertEqual(el1.stroke_color, "#ff7a66")
        XCTAssertEqual(el1.background_color, "transparent")
        XCTAssertEqual(el1.stroke_width, 3.25, accuracy: 1e-6)
        XCTAssertEqual(el1.opacity, 100)
        XCTAssertEqual(el1.x, 20.25, accuracy: 1e-6)
        XCTAssertEqual(el1.y, 20.5, accuracy: 1e-6)
        XCTAssertEqual(el1.width, 120.25, accuracy: 1e-6)
        XCTAssertEqual(el1.height, 39.625, accuracy: 1e-6)
        XCTAssertEqual(el1.points.count, 3)
        XCTAssertEqual(el1.points[0].x, 0.0, accuracy: 1e-6)
        XCTAssertEqual(el1.points[0].y, 0.0, accuracy: 1e-6)
        XCTAssertEqual(el1.points[0].pressure, 0.5, accuracy: 1e-6)
        XCTAssertEqual(el1.points[1].x, 70.5, accuracy: 1e-6)
        XCTAssertEqual(el1.points[1].y, 39.625, accuracy: 1e-6)
        XCTAssertEqual(el1.points[1].pressure, 0.5, accuracy: 1e-6)
        XCTAssertEqual(el1.points[2].x, 120.25, accuracy: 1e-6)
        XCTAssertEqual(el1.points[2].y, 24.75, accuracy: 1e-6)
        XCTAssertEqual(el1.points[2].pressure, 0.5, accuracy: 1e-6)

        let el2 = doc.elements[1]
        XCTAssertEqual(el2.id, "stroke-2")
        XCTAssertEqual(el2.kind, "Freedraw")
        XCTAssertEqual(el2.stroke_color, "#0087ff")
        XCTAssertEqual(el2.background_color, "transparent")
        XCTAssertEqual(el2.stroke_width, 5.5, accuracy: 1e-6)
        XCTAssertEqual(el2.opacity, 100)
        XCTAssertEqual(el2.x, 160.25, accuracy: 1e-6)
        XCTAssertEqual(el2.y, 80.5, accuracy: 1e-6)
        XCTAssertEqual(el2.width, 40.25, accuracy: 1e-6)
        XCTAssertEqual(el2.height, 30.25, accuracy: 1e-6)
        XCTAssertEqual(el2.points.count, 2)
        XCTAssertEqual(el2.points[0].x, 40.25, accuracy: 1e-6)
        XCTAssertEqual(el2.points[0].y, 30.25, accuracy: 1e-6)
        XCTAssertEqual(el2.points[0].pressure, 0.5, accuracy: 1e-6)
        XCTAssertEqual(el2.points[1].x, 0.0, accuracy: 1e-6)
        XCTAssertEqual(el2.points[1].y, 0.0, accuracy: 1e-6)
        XCTAssertEqual(el2.points[1].pressure, 0.5, accuracy: 1e-6)

        // Light theme background and Polish UTF-8 filename round-trip.
        vm.isDarkMode = false
        let polishPath = "Drawings/Szkic-Łódź.drawing.json"
        vm.saveDrawing(path: polishPath)
        XCTAssertTrue(
            vm.drawingSaveStatus.contains("Saved 2 stroke(s) (5 pts)")
                && vm.drawingSaveStatus.contains(polishPath),
            "Expected light-theme Polish save status, got: \(vm.drawingSaveStatus)"
        )
        let lightReadJson = try bridge.rpc(
            method: "drawing.read",
            paramsJson: "{\"path\":\"\(BrulionFFIBridge.jsonEscape(polishPath))\"}"
        )
        let lightReadData = try XCTUnwrap(lightReadJson.data(using: .utf8))
        let lightDoc = try JSONDecoder().decode(DrawingDocDto.self, from: lightReadData)
        XCTAssertEqual(lightDoc.background, "#fcfcff")
        XCTAssertEqual(lightDoc.elements.count, 2)

        // Invalid extension must surface an honest error status (never "Saved ...").
        vm.saveDrawing(path: "Drawings/bad.json")
        XCTAssertFalse(
            vm.drawingSaveStatus.contains("Saved "),
            "saveDrawing must not claim Saved for invalid extension: \(vm.drawingSaveStatus)"
        )
        XCTAssertTrue(
            vm.drawingSaveStatus.contains("Save error:")
                && vm.drawingSaveStatus.contains("invalid_extension"),
            "Expected honest invalid_extension error status, got: \(vm.drawingSaveStatus)"
        )

        // Empty path must refuse honestly.
        vm.saveDrawing(path: "")
        XCTAssertFalse(vm.drawingSaveStatus.contains("Saved "))
        XCTAssertTrue(vm.drawingSaveStatus.contains("Save error:"))

        // Invalid stroke width (negative, zero, > 200, non-finite) must refuse honestly.
        for badWidth: CGFloat in [-1.0, 0.0, 200.5, .nan, .infinity] {
            vm.clearDrawingStrokes()
            vm.addDrawingStroke(DrawingStroke(
                points: [CGPoint(x: 1, y: 2), CGPoint(x: 3, y: 4)],
                colorHex: 0xff7a66,
                lineWidth: badWidth
            ))
            vm.saveDrawing()
            XCTAssertFalse(
                vm.drawingSaveStatus.contains("Saved "),
                "saveDrawing must not claim Saved for invalid width \(badWidth): \(vm.drawingSaveStatus)"
            )
            XCTAssertTrue(vm.drawingSaveStatus.contains("Save error:"))
        }

        // Non-finite and out-of-bounds point coordinates must refuse honestly.
        for badPoint in [
            CGPoint(x: CGFloat.nan, y: 10),
            CGPoint(x: 10, y: CGFloat.infinity),
            CGPoint(x: 1_000_000.5, y: 10),
            CGPoint(x: -1_000_000.5, y: 10),
        ] {
            vm.clearDrawingStrokes()
            vm.addDrawingStroke(DrawingStroke(
                points: [badPoint, CGPoint(x: 10, y: 10)],
                colorHex: 0xff7a66,
                lineWidth: 2.0
            ))
            vm.saveDrawing()
            XCTAssertFalse(
                vm.drawingSaveStatus.contains("Saved "),
                "saveDrawing must not claim Saved for invalid point \(badPoint): \(vm.drawingSaveStatus)"
            )
            XCTAssertTrue(vm.drawingSaveStatus.contains("Save error:"))
        }

        // Span exceeding coordinate limit (each point in bounds, width = 1_200_000 > 1_000_000).
        vm.clearDrawingStrokes()
        vm.addDrawingStroke(DrawingStroke(
            points: [CGPoint(x: -600_000, y: 0), CGPoint(x: 600_000, y: 0)],
            colorHex: 0xff7a66,
            lineWidth: 2.0
        ))
        vm.saveDrawing()
        XCTAssertFalse(
            vm.drawingSaveStatus.contains("Saved "),
            "saveDrawing must not claim Saved for out-of-bounds span: \(vm.drawingSaveStatus)"
        )
        XCTAssertTrue(vm.drawingSaveStatus.contains("Save error:"))
    }

    @MainActor
    func testHybridRouterClassificationAndFailClosed() throws {
        // Exact registry of all 12 encryption.* (7) and lock.* (5) RPCs.
        XCTAssertEqual(BrulionHybridRouter.auditedRustCryptoMethods.count, 12)
        XCTAssertEqual(
            Set(BrulionHybridRouter.auditedRustCryptoMethods),
            Set(Self.all12CryptoMethods)
        )
        for method in Self.all12CryptoMethods {
            XCTAssertEqual(
                BrulionHybridRouter.classifyRoute(method: method),
                .auditedRustCrypto,
                "\(method) must classify as auditedRustCrypto"
            )
            XCTAssertTrue(BrulionHybridRouter.requiresRustCryptoTcb(method))
            // Leading/trailing whitespace must not bypass namespace routing.
            XCTAssertEqual(
                BrulionHybridRouter.classifyRoute(method: "  \(method)\n"),
                .auditedRustCrypto
            )
        }
        XCTAssertEqual(
            BrulionHybridRouter.classifyRoute(method: "encryption.futureCipher"),
            .auditedRustCrypto
        )
        XCTAssertEqual(
            BrulionHybridRouter.classifyRoute(method: "lock.futurePolicy"),
            .auditedRustCrypto
        )
        for bloodMethod in ["page.read", "journal.dayPage", "tasks.list", "habits.summary", "search.query", "backups.list"] {
            XCTAssertEqual(
                BrulionHybridRouter.classifyRoute(method: bloodMethod),
                .bloodCore,
                "\(bloodMethod) must classify as bloodCore"
            )
            XCTAssertFalse(BrulionHybridRouter.requiresRustCryptoTcb(bloodMethod))
        }

        // Unattached router with live Blood bridge still routes non-crypto to Blood
        // and fails closed with delegate_rust_ffi for ALL 12 crypto RPCs.
        let blood = try BrulionFFIBridge.openMemory()
        defer { blood.close() }
        let router = BrulionHybridRouter(bloodBridge: blood)
        XCTAssertFalse(router.isRustFfiLoaded)
        XCTAssertNil(router.loadedRustAbiVersion)

        let created = try router.rpc(method: "vault.create", paramsJson: "{\"path\":\"/brulion-router-test\"}")
        XCTAssertTrue(created.contains("\"open\":true"))

        for method in Self.all12CryptoMethods {
            let resp = try router.rpcRaw(method: method, paramsJson: "{}")
            XCTAssertTrue(
                BrulionFFIBridge.isFailClosedCryptoResponse(resp),
                "\(method) must fail closed with delegate_rust_ffi when Rust FFI is unattached, got: \(resp.json)"
            )
            if case .delegateRustFfi = router.rpcOutcome(method: method, paramsJson: "{}") {
                // Expected fail-closed classification
            } else {
                XCTFail("\(method) outcome must classify as .delegateRustFfi")
            }
        }

        // Pre-FFI input validation: empty method & oversized > 4 MiB crypto payload.
        let emptyResp = try router.rpcRaw(method: "   ", paramsJson: "{}")
        XCTAssertEqual(emptyResp.status, .invalidArgument)
        let oversized = String(repeating: "a", count: BrulionHybridRouter.maxCryptoPayloadBytes + 1)
        let overResp = try router.rpcRaw(method: "encryption.encryptNote", paramsJson: oversized)
        XCTAssertEqual(overResp.status, .invalidArgument)

        // Missing library path fails explicitly rather than silently falling back.
        XCTAssertThrowsError(
            try BrulionHybridRouter.loadRust(libraryPath: "/nonexistent/libbrulion_platform_ffi.dylib")
        ) { error in
            guard case BrulionHybridRouterError.libraryLoadFailed = error else {
                XCTFail("Expected libraryLoadFailed, got \(error)")
                return
            }
        }

        // ViewModel integration keeps Blood-only behavior intact while honoring router fail-closed checks.
        let vm = BrulionViewModel(bridge: blood, hybridRouter: router, autoBootstrap: false)
        XCTAssertFalse(vm.isRustCryptoAttached)
        XCTAssertTrue(vm.cryptoTcbVerified)
        XCTAssertFalse(vm.rustCryptoBackendLoaded)
        if case .delegateRustFfi = vm.callRpcOutcome(method: "encryption.encryptNote", paramsJson: "{}") {
            // Expected fail-closed outcome
        } else {
            XCTFail("ViewModel.callRpcOutcome must return .delegateRustFfi when Rust FFI is unattached")
        }
    }

    func testHybridRouterLiveAuditedRustE2EERoundTrip() throws {
        let env = ProcessInfo.processInfo.environment
        guard let libPath = env[BrulionHybridRouter.rustLibEnvVar],
              !libPath.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        else {
            throw XCTSkip("BRULION_RUST_FFI_LIB not set; live audited Rust E2EE round-trip runs when libbrulion_platform_ffi is provided")
        }

        let router = try BrulionHybridRouter.loadRust(libraryPath: libPath)
        defer { router.detachRust() }
        XCTAssertTrue(router.isRustFfiLoaded)
        XCTAssertEqual(router.loadedRustAbiVersion, 1)

        // Create vault & Polish note on the Rust FFI session.
        let created = try router.callRustRaw(
            method: "vault.create",
            paramsJson: "{\"name\":\"Swift Hybrid Vault\",\"path\":\"/swift-hybrid-e2ee\"}"
        )
        XCTAssertEqual(created.status, .ok, "Rust vault.create failed: \(created.json)")

        let initialLock = try router.rpc(method: "lock.status", paramsJson: "{}")
        XCTAssertTrue(initialLock.contains("\"locked\":false"), "Unexpected lock.status: \(initialLock)")

        let pageCreated = try router.callRustRaw(
            method: "page.create",
            paramsJson: "{\"title\":\"Sekretna\"}"
        )
        XCTAssertEqual(pageCreated.status, .ok)
        let pageId = try extractJsonStringField(pageCreated.json, key: "id")

        let initialStatus = try router.rpc(
            method: "encryption.status",
            paramsJson: "{\"pageId\":\"\(BrulionFFIBridge.jsonEscape(pageId))\"}"
        )
        XCTAssertTrue(initialStatus.contains("\"isEncryptedNote\":false"))

        // 1. Inline AEAD encryption / wrong password rejection / exact Polish UTF-8 recovery.
        let secret = "Tajna notatka: zażółć gęślą jaźń — ąćęłńóśźż"
        let encInline = try router.rpc(
            method: "encryption.encryptInline",
            paramsJson: "{\"pageId\":\"\(BrulionFFIBridge.jsonEscape(pageId))\",\"text\":\"\(BrulionFFIBridge.jsonEscape(secret))\",\"password\":\"SilneHaslo123!\"}"
        )
        XCTAssertTrue(encInline.contains("\"ok\":true"))
        let fragment = try extractJsonStringField(encInline, key: "fragment")
        XCTAssertFalse(fragment.contains("zażółć"))
        XCTAssertFalse(fragment.contains("Tajna notatka"))

        let badInline = try router.rpcRaw(
            method: "encryption.decryptInline",
            paramsJson: "{\"pageId\":\"\(BrulionFFIBridge.jsonEscape(pageId))\",\"spanIndex\":0,\"password\":\"ZleHaslo999!\"}"
        )
        XCTAssertTrue(badInline.status == .rpcError || badInline.json.contains("\"ok\":false"))

        let decInline = try router.rpc(
            method: "encryption.decryptInline",
            paramsJson: "{\"pageId\":\"\(BrulionFFIBridge.jsonEscape(pageId))\",\"spanIndex\":0,\"password\":\"SilneHaslo123!\"}"
        )
        XCTAssertEqual(try extractJsonStringField(decInline, key: "plaintext"), secret)

        // 2. Full whole-note E2EE round-trip (.md -> .mdenc -> lock -> wrong pw -> decrypt -> .md).
        let noteCreated = try router.callRustRaw(
            method: "page.create",
            paramsJson: "{\"title\":\"TajnaNotatka\"}"
        )
        let noteId = try extractJsonStringField(noteCreated.json, key: "id")
        let noteBody = "# Poufne\nZażółć gęślą jaźń — 100% szyfrowane!"
        let written = try router.callRustRaw(
            method: "page.write",
            paramsJson: "{\"pageId\":\"\(BrulionFFIBridge.jsonEscape(noteId))\",\"content\":\"\(BrulionFFIBridge.jsonEscape(noteBody))\"}"
        )
        XCTAssertEqual(written.status, .ok)

        let encNote = try router.rpc(
            method: "encryption.encryptNote",
            paramsJson: "{\"pageId\":\"\(BrulionFFIBridge.jsonEscape(noteId))\",\"password\":\"HasloNotatki!2026\"}"
        )
        let encNoteId = try extractJsonStringField(encNote, key: "pageId")
        XCTAssertTrue(encNoteId.hasSuffix(".mdenc"))

        _ = try router.rpc(
            method: "encryption.lockNote",
            paramsJson: "{\"pageId\":\"\(BrulionFFIBridge.jsonEscape(encNoteId))\"}"
        )
        let lockedStatus = try router.rpc(
            method: "encryption.status",
            paramsJson: "{\"pageId\":\"\(BrulionFFIBridge.jsonEscape(encNoteId))\"}"
        )
        XCTAssertTrue(lockedStatus.contains("\"isEncryptedNote\":true"))
        XCTAssertTrue(lockedStatus.contains("\"isUnlocked\":false"))

        let badUnlock = try router.rpcRaw(
            method: "encryption.unlockNote",
            paramsJson: "{\"pageId\":\"\(BrulionFFIBridge.jsonEscape(encNoteId))\",\"password\":\"ZleHaslo!000\"}"
        )
        XCTAssertTrue(badUnlock.status == .rpcError || badUnlock.json.contains("\"ok\":false"))

        let badDecrypt = try router.rpcRaw(
            method: "encryption.decryptNotePermanently",
            paramsJson: "{\"pageId\":\"\(BrulionFFIBridge.jsonEscape(encNoteId))\",\"password\":\"ZleHaslo!000\"}"
        )
        XCTAssertTrue(badDecrypt.status == .rpcError || badDecrypt.json.contains("\"ok\":false"))

        let decNote = try router.rpc(
            method: "encryption.decryptNotePermanently",
            paramsJson: "{\"pageId\":\"\(BrulionFFIBridge.jsonEscape(encNoteId))\",\"password\":\"HasloNotatki!2026\"}"
        )
        let decNoteId = try extractJsonStringField(decNote, key: "pageId")
        XCTAssertTrue(decNoteId.hasSuffix(".md"))
        let restoredRead = try router.callRustRaw(
            method: "page.read",
            paramsJson: "{\"pageId\":\"\(BrulionFFIBridge.jsonEscape(decNoteId))\"}"
        )
        XCTAssertEqual(try extractJsonStringField(restoredRead.json, key: "content"), noteBody)

        // Detaching Rust must immediately restore fail-closed delegate_rust_ffi behavior.
        router.detachRust()
        XCTAssertFalse(router.isRustFfiLoaded)
        let afterDetach = try router.rpcRaw(method: "lock.status", paramsJson: "{}")
        XCTAssertTrue(BrulionFFIBridge.isFailClosedCryptoResponse(afterDetach))
    }

    @MainActor
    func testHostEffectFailClosedAndBundleAutoDiscovery() throws {
        let expectedKinds: [String] = [
            "host_sandbox_vm_required",
            "host_pdf_codec_required",
            "host_image_codec_required",
            "host_tls_required",
            "host_process_runtime_required",
            "host_os_adapter_required",
            "host_pty_required",
            "host_stt_runtime_required",
            "host_llm_provider_required",
            "delegate_rust_ffi",
        ]
        XCTAssertEqual(BrulionHybridRouter.canonicalHostEffectKinds.count, 10)
        XCTAssertEqual(Set(BrulionHybridRouter.canonicalHostEffectKinds), Set(expectedKinds))

        // Unattached router fails closed with delegate_rust_ffi for every canonical HostEffect kind.
        let unattached = BrulionHybridRouter(bloodBridge: nil)
        for kind in expectedKinds {
            let resp = try unattached.hostEffectRaw(effectKind: kind, payloadJson: "{}")
            XCTAssertTrue(
                BrulionFFIBridge.isFailClosedCryptoResponse(resp),
                "hostEffect '\(kind)' must fail closed when unattached, got: \(resp.json)"
            )
            if case .delegateRustFfi = unattached.hostEffectOutcome(effectKind: kind, payloadJson: "{}") {
                // Expected fail-closed classification
            } else {
                XCTFail("hostEffectOutcome('\(kind)') must classify as .delegateRustFfi")
            }
        }

        // Pre-FFI guards reject empty kind and oversized > 4 MiB payload.
        XCTAssertEqual(
            try unattached.hostEffectRaw(effectKind: "   ", payloadJson: "{}").status,
            .invalidArgument
        )
        let oversized = String(repeating: "x", count: BrulionHybridRouter.maxCryptoPayloadBytes + 1)
        XCTAssertEqual(
            try unattached.hostEffectRaw(effectKind: "host_sandbox_vm_required", payloadJson: oversized).status,
            .invalidArgument
        )

        // ViewModel fails closed both without a router and with an unattached router.
        let vmNoRouter = BrulionViewModel(bridge: nil, hybridRouter: nil, autoBootstrap: false)
        if case .delegateRustFfi = vmNoRouter.callHostEffect(
            effectKind: "host_sandbox_vm_required",
            payloadJson: "{\"op\":\"wasm_list\"}"
        ) {
            // Expected fail-closed outcome
        } else {
            XCTFail("ViewModel without hybridRouter must fail closed with .delegateRustFfi")
        }
        vmNoRouter.attachHybridRouter(unattached)
        if case .delegateRustFfi = vmNoRouter.callHostEffect(
            effectKind: "host_tls_required",
            payloadJson: "{\"op\":\"validate_url\",\"url\":\"https://example.com\"}"
        ) {
            // Expected fail-closed outcome
        } else {
            XCTFail("ViewModel with unattached router must fail closed with .delegateRustFfi")
        }

        // Auto-discovery of ../Frameworks/libbrulion_platform_ffi.dylib inside a fake .app bundle.
        let fm = FileManager.default
        let tempRoot = fm.temporaryDirectory.appendingPathComponent("brulion-apple-bundle-\(UUID().uuidString)")
        let macosDir = tempRoot.appendingPathComponent("Brulion.app/Contents/MacOS")
        let frameworksDir = tempRoot.appendingPathComponent("Brulion.app/Contents/Frameworks")
        let fakeExec = macosDir.appendingPathComponent("BrulionApp")
        let fakeDylib = frameworksDir.appendingPathComponent("libbrulion_platform_ffi.dylib")
        try fm.createDirectory(at: macosDir, withIntermediateDirectories: true)
        defer { try? fm.removeItem(at: tempRoot) }
        try Data().write(to: fakeExec)

        XCTAssertNil(
            BrulionHybridRouter.discoverBundledRustLibraryPath(executableURL: fakeExec, argv0: nil)
        )
        let absentRouter = try BrulionHybridRouter.fromEnvironment(
            bloodBridge: nil,
            environment: [:],
            executableURL: fakeExec,
            argv0: nil
        )
        XCTAssertFalse(absentRouter.isRustFfiLoaded)

        try fm.createDirectory(at: frameworksDir, withIntermediateDirectories: true)
        try Data().write(to: fakeDylib)
        let expectedPath = fakeDylib.resolvingSymlinksInPath().standardizedFileURL.path
        XCTAssertEqual(
            BrulionHybridRouter.discoverBundledRustLibraryPath(executableURL: fakeExec, argv0: nil),
            expectedPath
        )
        XCTAssertEqual(
            BrulionHybridRouter.discoverBundledRustLibraryPath(executableURL: nil, argv0: fakeExec.path),
            expectedPath
        )

        // Explicit BRULION_RUST_FFI_LIB overrides auto-discovery and fails closed on invalid path.
        XCTAssertThrowsError(
            try BrulionHybridRouter.fromEnvironment(
                bloodBridge: nil,
                environment: [BrulionHybridRouter.rustLibEnvVar: "/nonexistent/override.dylib"],
                executableURL: fakeExec,
                argv0: fakeExec.path
            )
        ) { error in
            guard case BrulionHybridRouterError.libraryLoadFailed = error else {
                XCTFail("Expected libraryLoadFailed for explicit invalid BRULION_RUST_FFI_LIB, got \(error)")
                return
            }
        }
    }

    @MainActor
    func testVoiceOverAccessibilityIdentifiersAndPolishUtf8() throws {
        var allIds: [String] = []
        for dest in DestinationKind.allCases {
            let id = dest.accessibilityIdentifier
            XCTAssertTrue(id.hasPrefix("nav."), "Unexpected destination ID: \(id)")
            XCTAssertFalse(id.contains(" "), "Destination ID must not contain spaces: \(id)")
            XCTAssertTrue(id.unicodeScalars.allSatisfy(\.isASCII), "VoiceOver ID must be ASCII: \(id)")
            allIds.append(id)
        }
        for section in SettingsSectionId.allCases {
            let id = section.accessibilityIdentifier
            XCTAssertTrue(id.hasPrefix("settings."), "Unexpected settings ID: \(id)")
            XCTAssertFalse(id.contains(" "), "Settings ID must not contain spaces: \(id)")
            XCTAssertTrue(id.unicodeScalars.allSatisfy(\.isASCII), "VoiceOver ID must be ASCII: \(id)")
            allIds.append(id)
        }
        for aux in AuxiliaryViewKind.allCases {
            let id = aux.accessibilityIdentifier
            XCTAssertTrue(id.hasPrefix("aux."), "Unexpected auxiliary ID: \(id)")
            XCTAssertFalse(id.contains(" "), "Auxiliary ID must not contain spaces: \(id)")
            XCTAssertTrue(id.unicodeScalars.allSatisfy(\.isASCII), "VoiceOver ID must be ASCII: \(id)")
            allIds.append(id)
        }
        XCTAssertEqual(allIds.count, 47)
        XCTAssertEqual(Set(allIds).count, 47, "All 47 VoiceOver accessibility identifiers must be unique")

        // Verify Polish UTF-8 labels across all 21 destinations via live Blood i18n.
        let vm = BrulionViewModel(bridge: nil, autoBootstrap: false)
        vm.bootstrap(vaultPath: "/brulion-apple-voiceover")
        vm.setLocale(.pl)
        for dest in DestinationKind.allCases {
            let label = vm.label(for: dest)
            XCTAssertFalse(label.isEmpty, "Polish label empty for \(dest.rawValue)")
            XCTAssertNotEqual(label, dest.i18nKey, "Missing Polish translation for \(dest.i18nKey)")
        }
        XCTAssertEqual(vm.label(for: .journal), "Dziennik")
        XCTAssertEqual(vm.label(for: .allPages), "Wszystkie strony")
        XCTAssertEqual(vm.label(for: .attachments), "Załączniki")
        XCTAssertEqual(vm.label(for: .settings), "Ustawienia")
        XCTAssertEqual(vm.translate(key: "count.tasks", count: 1), "1 zadanie")
        XCTAssertEqual(vm.translate(key: "count.tasks", count: 2), "2 zadania")
        XCTAssertEqual(vm.translate(key: "count.tasks", count: 5), "5 zadań")
        XCTAssertEqual(vm.translate(key: "count.tasks", count: 23), "23 zadania")
    }

    func testHybridRouterLiveHostEffects() throws {
        let env = ProcessInfo.processInfo.environment
        guard let libPath = env[BrulionHybridRouter.rustLibEnvVar],
              !libPath.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        else {
            throw XCTSkip("BRULION_RUST_FFI_LIB not set; live HostEffect tests run when libbrulion_platform_ffi is provided")
        }

        let router = try BrulionHybridRouter.loadRust(libraryPath: libPath)
        defer { router.detachRust() }
        XCTAssertTrue(router.isRustFfiLoaded)

        // 1. Luau eval with arithmetic + Polish UTF-8 round-trip.
        let luauResp = try router.hostEffectRaw(
            effectKind: "host_sandbox_vm_required",
            payloadJson: "{\"op\":\"luau_eval\",\"code\":\"return { sum = 20 + 22, greeting = \\\"zażółć gęślą jaźń\\\" }\",\"name\":\"swift-test-luau\"}"
        )
        XCTAssertEqual(luauResp.status, .ok, "luau_eval failed: \(luauResp.json)")
        let luauObj = try parseJsonObject(luauResp.json)
        XCTAssertEqual(luauObj["engine"] as? String, "luau")
        let luauValue = luauObj["value"] as? [String: Any]
        XCTAssertEqual((luauValue?["sum"] as? NSNumber)?.intValue, 42)
        XCTAssertEqual(luauValue?["greeting"] as? String, "zażółć gęślą jaźń")

        let luauErrResp = try router.hostEffectRaw(
            effectKind: "host_sandbox_vm_required",
            payloadJson: "{\"op\":\"luau_eval\",\"code\":\"error('boom')\"}"
        )
        XCTAssertEqual(luauErrResp.status, .rpcError)
        XCTAssertEqual(try extractJsonStringField(luauErrResp.json, key: "code"), "sandbox_error")

        // 2. wasmi 4 built-in plugins: list, inspect all 4, and render a view on `nawyki`.
        let listResp = try router.hostEffectRaw(
            effectKind: "host_sandbox_vm_required",
            payloadJson: "{\"op\":\"wasm_list\"}"
        )
        XCTAssertEqual(listResp.status, .ok, "wasm_list failed: \(listResp.json)")
        let listObj = try parseJsonObject(listResp.json)
        XCTAssertEqual(listObj["engine"] as? String, "wasmi")
        XCTAssertEqual((listObj["count"] as? NSNumber)?.intValue, 4)
        let plugins = listObj["plugins"] as? [[String: Any]] ?? []
        let pluginIds = Set(plugins.compactMap { $0["id"] as? String })
        let expectedPlugins: Set<String> = ["silownia", "asystent", "nawyki", "fiszki"]
        XCTAssertTrue(expectedPlugins.isSubset(of: pluginIds), "Unexpected plugin IDs: \(pluginIds)")

        var nawykiFirstView: String?
        for pluginId in ["silownia", "asystent", "nawyki", "fiszki"] {
            let inspResp = try router.hostEffectRaw(
                effectKind: "host_sandbox_vm_required",
                payloadJson: "{\"op\":\"wasm_inspect\",\"pluginId\":\"\(pluginId)\",\"language\":\"pl\"}"
            )
            XCTAssertEqual(inspResp.status, .ok, "wasm_inspect(\(pluginId)) failed: \(inspResp.json)")
            let inspObj = try parseJsonObject(inspResp.json)
            XCTAssertEqual(inspObj["pluginId"] as? String, pluginId)
            let cmds = inspObj["commands"] as? [[String: Any]] ?? []
            let views = inspObj["views"] as? [[String: Any]] ?? []
            XCTAssertFalse(cmds.isEmpty && views.isEmpty, "Plugin '\(pluginId)' exposed neither commands nor views")
            if pluginId == "nawyki" {
                nawykiFirstView = views.first?["name"] as? String
            }
        }
        let viewName = try XCTUnwrap(nawykiFirstView, "nawyki must expose at least one view")
        let renderResp = try router.hostEffectRaw(
            effectKind: "host_sandbox_vm_required",
            payloadJson: "{\"op\":\"wasm_render_view\",\"pluginId\":\"nawyki\",\"view\":\"\(BrulionFFIBridge.jsonEscape(viewName))\",\"language\":\"pl\",\"params\":{}}"
        )
        XCTAssertEqual(renderResp.status, .ok, "wasm_render_view failed: \(renderResp.json)")
        let renderObj = try parseJsonObject(renderResp.json)
        XCTAssertEqual(renderObj["engine"] as? String, "wasmi")
        XCTAssertEqual(renderObj["ok"] as? Bool, true)
        XCTAssertEqual(renderObj["pluginId"] as? String, "nawyki")

        // 3. SSRF & plaintext HTTP refusal via host_tls_required.
        let safeUrlResp = try router.hostEffectRaw(
            effectKind: "host_tls_required",
            payloadJson: "{\"op\":\"validate_url\",\"url\":\"https://example.com/api\"}"
        )
        XCTAssertEqual(safeUrlResp.status, .ok, "validate_url failed: \(safeUrlResp.json)")
        XCTAssertEqual(try parseJsonObject(safeUrlResp.json)["ssrfSafe"] as? Bool, true)

        let httpResp = try router.hostEffectRaw(
            effectKind: "host_tls_required",
            payloadJson: "{\"op\":\"validate_url\",\"url\":\"http://example.com/api\"}"
        )
        XCTAssertEqual(httpResp.status, .rpcError)
        XCTAssertEqual(try extractJsonStringField(httpResp.json, key: "code"), "plaintext_http_rejected")

        for blockedUrl in [
            "https://127.0.0.1/internal",
            "https://10.20.30.40/admin",
            "https://192.168.0.1/router",
            "https://169.254.169.254/latest/meta-data/",
            "https://localhost/secret",
            "https://[::1]/secret",
        ] {
            let blockedResp = try router.hostEffectRaw(
                effectKind: "host_tls_required",
                payloadJson: "{\"op\":\"validate_url\",\"url\":\"\(blockedUrl)\"}"
            )
            XCTAssertEqual(blockedResp.status, .rpcError, "Expected SSRF refusal for \(blockedUrl)")
            XCTAssertEqual(
                try extractJsonStringField(blockedResp.json, key: "code"),
                "ssrf_blocked",
                "Expected ssrf_blocked for \(blockedUrl)"
            )
        }

        let ssrfReqResp = try router.hostEffectRaw(
            effectKind: "host_tls_required",
            payloadJson: "{\"op\":\"request\",\"url\":\"https://127.0.0.1:9/boom\"}"
        )
        XCTAssertEqual(ssrfReqResp.status, .rpcError)
        XCTAssertEqual(try extractJsonStringField(ssrfReqResp.json, key: "code"), "ssrf_blocked")

        // 4. App Lock refuses sensitive HostEffects until unlocked with PIN.
        let vCreated = try router.callRustRaw(
            method: "vault.create",
            paramsJson: "{\"path\":\"/swift-host-effect-lock\",\"name\":\"LockTest\"}"
        )
        XCTAssertEqual(vCreated.status, .ok, "vault.create failed: \(vCreated.json)")

        _ = try router.rpc(
            method: "lock.configure",
            paramsJson: "{\"enabled\":true,\"method\":\"pin\",\"pin\":\"1234\",\"idleMinutes\":0}"
        )
        let lockReply = try router.rpc(method: "lock.lock", paramsJson: "{}")
        XCTAssertEqual(try parseJsonObject(lockReply)["locked"] as? Bool, true)

        for (kind, payload) in [
            ("host_sandbox_vm_required", "{\"op\":\"luau_eval\",\"code\":\"return 1\"}"),
            ("host_tls_required", "{\"op\":\"validate_url\",\"url\":\"https://example.com\"}"),
            ("host_os_adapter_required", "{\"op\":\"vault_reveal_path\",\"relPath\":\"Projekty/Żółw.md\"}"),
            ("host_os_adapter_required", "{\"op\":\"keychain_get\",\"key\":\"secret\"}"),
        ] {
            let lockedResp = try router.hostEffectRaw(effectKind: kind, payloadJson: payload)
            XCTAssertEqual(lockedResp.status, .rpcError, "Expected app_locked refusal for \(kind)")
            XCTAssertEqual(
                try extractJsonStringField(lockedResp.json, key: "code"),
                "app_locked",
                "Expected app_locked for \(kind), got: \(lockedResp.json)"
            )
        }

        let unlockReply = try router.rpc(method: "lock.unlock", paramsJson: "{\"pin\":\"1234\"}")
        XCTAssertEqual(try parseJsonObject(unlockReply)["unlocked"] as? Bool, true)

        let resumedResp = try router.hostEffectRaw(
            effectKind: "host_sandbox_vm_required",
            payloadJson: "{\"op\":\"luau_eval\",\"code\":\"return 7 * 6\"}"
        )
        XCTAssertEqual(resumedResp.status, .ok, "Expected HostEffect to resume after unlock: \(resumedResp.json)")
        XCTAssertEqual((try parseJsonObject(resumedResp.json)["value"] as? NSNumber)?.intValue, 42)

        // Detaching Rust must immediately restore fail-closed delegate_rust_ffi for HostEffects.
        router.detachRust()
        let afterDetach = try router.hostEffectRaw(
            effectKind: "host_sandbox_vm_required",
            payloadJson: "{\"op\":\"wasm_list\"}"
        )
        XCTAssertTrue(BrulionFFIBridge.isFailClosedCryptoResponse(afterDetach))
    }

    func testDiskBackedVaultPersistenceAcrossReopen() throws {
        let fm = FileManager.default
        let tempRoot = fm.temporaryDirectory.appendingPathComponent("brulion-apple-disk-\(UUID().uuidString)")
        let configDir = tempRoot.appendingPathComponent("config")
        let dataDir = tempRoot.appendingPathComponent("data")
        let vaultDir = tempRoot.appendingPathComponent("notatki-łódź")
        try fm.createDirectory(at: configDir, withIntermediateDirectories: true)
        try fm.createDirectory(at: dataDir, withIntermediateDirectories: true)
        defer { try? fm.removeItem(at: tempRoot) }

        let notePath = "Projekty/Łódź-Zażółć.md"
        let noteBody = "# Zażółć gęślą jaźń\nTrwałe zapisanie na dysku — ąćęłńóśźż.\n"

        // Session 1: create disk-backed vault and populate Polish UTF-8 data across domains.
        let s1 = try BrulionFFIBridge.openDisk(configDir: configDir.path, dataDir: dataDir.path)
        let vCreated = try s1.rpc(
            method: "vault.create",
            paramsJson: "{\"path\":\"\(BrulionFFIBridge.jsonEscape(vaultDir.path))\"}"
        )
        XCTAssertTrue(vCreated.contains("\"open\":true"), "vault.create failed: \(vCreated)")

        _ = try s1.rpc(
            method: "page.create",
            paramsJson: "{\"path\":\"\(BrulionFFIBridge.jsonEscape(notePath))\",\"content\":\"\(BrulionFFIBridge.jsonEscape(noteBody))\"}"
        )
        _ = try s1.rpc(method: "journal.dayPage", paramsJson: "{\"date\":\"2026-12-27\"}")
        _ = try s1.rpc(method: "tasks.add", paramsJson: "{\"text\":\"Kupić żółtą kredę\"}")
        _ = try s1.rpc(method: "habits.create", paramsJson: "{\"name\":\"Medytacja\",\"schedule\":\"daily\"}")
        _ = try s1.rpc(
            method: "bases.save",
            paramsJson: "{\"path\":\"projekty.base\",\"yaml\":\"views:\\n  - type: table\\n    name: All\\n    order:\\n      - file.name\\n\"}"
        )
        _ = try s1.rpc(method: "backups.create", paramsJson: "{}")
        XCTAssertGreaterThan(try s1.persistenceRev(), 0)

        // Close & double-close safety + explicit error after close.
        s1.close()
        XCTAssertFalse(s1.isOpen)
        s1.close()
        XCTAssertThrowsError(try s1.rpc(method: "vault.status", paramsJson: "{}")) { error in
            guard case BrulionBridgeError.sessionClosed = error else {
                XCTFail("Expected sessionClosed after close(), got \(error)")
                return
            }
        }

        // Session 2: reopen disk-backed session and confirm persistence.
        let s2 = try BrulionFFIBridge.openDisk(configDir: configDir.path, dataDir: dataDir.path)
        defer { s2.close() }
        let vOpened = try s2.rpc(
            method: "vault.open",
            paramsJson: "{\"path\":\"\(BrulionFFIBridge.jsonEscape(vaultDir.path))\"}"
        )
        XCTAssertTrue(vOpened.contains("\"open\":true"), "vault.open failed: \(vOpened)")

        let readBack = try s2.rpc(
            method: "page.read",
            paramsJson: "{\"pageId\":\"\(BrulionFFIBridge.jsonEscape(notePath))\"}"
        )
        XCTAssertTrue(readBack.contains("ąćęłńóśźż"), "page.read lost Polish UTF-8 across reopen: \(readBack)")
        XCTAssertTrue(readBack.contains("Trwałe zapisanie na dysku"), "page.read lost body across reopen: \(readBack)")

        let tasks = try s2.rpc(method: "tasks.list", paramsJson: "{\"includeDone\":true}")
        XCTAssertTrue(tasks.contains("Kupić żółtą kredę"), "tasks.list lost task across reopen: \(tasks)")

        let habits = try s2.rpc(method: "habits.summary", paramsJson: "{}")
        XCTAssertTrue(habits.contains("Medytacja"), "habits.summary lost habit across reopen: \(habits)")

        let bases = try s2.rpc(method: "bases.list", paramsJson: "{}")
        XCTAssertTrue(bases.contains("projekty.base"), "bases.list lost base across reopen: \(bases)")

        let backups = try s2.rpc(method: "backups.list", paramsJson: "{}")
        XCTAssertGreaterThan(backups.count, 2, "backups.list returned empty after reopen: \(backups)")

        let search = try s2.rpc(method: "search.query", paramsJson: "{\"query\":\"Zażółć\"}")
        XCTAssertTrue(search.contains("Łódź-Zażółć.md"), "search.query missed persisted Polish note: \(search)")
    }

    func testPolishUtf8CrudAcrossAllDomains() throws {
        let s = try BrulionFFIBridge.openMemory()
        defer { s.close() }
        _ = try s.rpc(method: "vault.create", paramsJson: "{\"path\":\"/brulion-apple-crud\"}")

        // 1. Notes: create, read, write, rename, delete (Polish UTF-8)
        let noteA = "Projekty/Łódź.md"
        let noteB = "Projekty/Gdańsk.md"
        _ = try s.rpc(
            method: "page.create",
            paramsJson: "{\"path\":\"\(noteA)\",\"content\":\"# Łódź\\nZażółć gęślą jaźń — ąćęłńóśźż\\nZobacz [[Kraków]].\"}"
        )
        XCTAssertTrue(try s.rpc(method: "page.read", paramsJson: "{\"pageId\":\"\(noteA)\"}").contains("ąćęłńóśźż"))
        _ = try s.rpc(
            method: "page.write",
            paramsJson: "{\"pageId\":\"\(noteA)\",\"content\":\"# Łódź\\nZaktualizowana żółć — ąćęłńóśźż\\nZobacz [[Kraków]].\\n- [ ] Napisać test #dom\"}"
        )
        XCTAssertTrue(try s.rpc(method: "page.read", paramsJson: "{\"pageId\":\"\(noteA)\"}").contains("Zaktualizowana żółć"))
        _ = try s.rpc(
            method: "page.create",
            paramsJson: "{\"path\":\"Projekty/Kraków.md\",\"content\":\"# Kraków\\nPołączona z [[Łódź]] #dom\\nstatus:: aktywny\"}"
        )
        _ = try s.rpc(
            method: "page.create",
            paramsJson: "{\"path\":\"Projekty/Tymczasowa.md\",\"content\":\"# Tymczasowa\"}"
        )
        _ = try s.rpc(
            method: "page.rename",
            paramsJson: "{\"pageId\":\"Projekty/Tymczasowa.md\",\"newPath\":\"\(noteB)\"}"
        )
        XCTAssertTrue(try s.rpc(method: "page.read", paramsJson: "{\"pageId\":\"\(noteB)\"}").contains("Tymczasowa"))
        _ = try s.rpc(method: "page.delete", paramsJson: "{\"pageId\":\"\(noteB)\"}")

        // 2. Journal
        let day = try s.rpc(method: "journal.dayPage", paramsJson: "{\"date\":\"2026-12-27\"}")
        XCTAssertTrue(day.contains("2026-12-27"))
        let jList = try s.rpc(method: "journal.list", paramsJson: "{}")
        XCTAssertTrue(jList.contains("2026-12-27"))

        // 3. Tasks
        let tAdd = try s.rpc(method: "tasks.add", paramsJson: "{\"text\":\"Zadanie żółwia ąćęłńóśźż\"}")
        XCTAssertTrue(tAdd.contains("Zadanie żółwia"))
        let tList = try s.rpc(method: "tasks.list", paramsJson: "{\"includeDone\":true}")
        XCTAssertTrue(tList.contains("Zadanie żółwia"))
        let tToggle = try s.rpc(method: "tasks.toggle", paramsJson: "{\"pageId\":\"\(noteA)\",\"lineIdx\":3}")
        XCTAssertTrue(tToggle.contains("\"completed\":true"), "tasks.toggle failed: \(tToggle)")

        // 4. Habits (create, log, summary, toggle, update, delete)
        // Omit "date" so Blood uses the session's live UTC date (independent of CI clock).
        let hCreate = try s.rpc(method: "habits.create", paramsJson: "{\"name\":\"Śpiew\",\"schedule\":\"daily\"}")
        XCTAssertTrue(hCreate.contains("Śpiew"))
        let hLog = try s.rpc(method: "habits.log", paramsJson: "{\"name\":\"Śpiew\",\"value\":\"15m\"}")
        XCTAssertTrue(hLog.contains("\"current_streak\":1"), "habits.log did not increment streak: \(hLog)")
        XCTAssertTrue(try s.rpc(method: "habits.summary", paramsJson: "{}").contains("Śpiew"))
        let hToggle = try s.rpc(method: "habits.toggle", paramsJson: "{\"name\":\"Śpiew\"}")
        XCTAssertTrue(hToggle.contains("\"current_streak\":0"), "habits.toggle did not clear streak: \(hToggle)")
        let hUpdate = try s.rpc(method: "habits.update", paramsJson: "{\"name\":\"Śpiew\",\"newName\":\"Czytanie\",\"schedule\":\"weekdays\"}")
        XCTAssertTrue(hUpdate.contains("Czytanie"))
        let hDelete = try s.rpc(method: "habits.delete", paramsJson: "{\"name\":\"Czytanie\"}")
        XCTAssertTrue(hDelete.contains("\"summaries\":[]"), "habits.delete did not clear summaries: \(hDelete)")
        XCTAssertEqual(try s.rpc(method: "habits.summary", paramsJson: "{}"), "[]")

        // 5. Flashcards (create note, due, stats, review)
        _ = try s.rpc(
            method: "page.create",
            paramsJson: "{\"path\":\"Fiszki.md\",\"content\":\"#fiszki/swift\\nCo robi ARC w Swift? :: Zarządza pamięcią bez GC\\n\"}"
        )
        let fDue = try s.rpc(method: "flashcards.due", paramsJson: "{}")
        XCTAssertTrue(fDue.contains("Co robi ARC w Swift?"), "flashcards.due missing card: \(fDue)")
        let fStats = try s.rpc(method: "flashcards.stats", paramsJson: "{}")
        XCTAssertTrue(fStats.contains("\"total\":1"), "flashcards.stats mismatch: \(fStats)")
        let cardId = try extractFirstArrayObjectStringField(fDue, key: "id")
        let fRev = try s.rpc(
            method: "flashcards.review",
            paramsJson: "{\"cardId\":\"\(BrulionFFIBridge.jsonEscape(cardId))\",\"grade\":\"Good\"}"
        )
        XCTAssertTrue(fRev.contains("interval_days"), "flashcards.review missing interval_days: \(fRev)")

        // 6. Gym (exercises, startPlan, logSet, summary)
        let gEx = try s.rpc(method: "gym.exercises", paramsJson: "{\"query\":\"przysiad\"}")
        XCTAssertGreaterThan(gEx.count, 2, "gym.exercises empty: \(gEx)")
        let gPlan = try s.rpc(method: "gym.startPlan", paramsJson: "{\"plan\":\"FBW A\",\"date\":\"2026-12-26\"}")
        XCTAssertTrue(gPlan.contains("2026-12-26"))
        let gSet = try s.rpc(
            method: "gym.logSet",
            paramsJson: "{\"exercise\":\"Przysiad\",\"weightKg\":100.0,\"reps\":5,\"sets\":5,\"date\":\"2026-12-26\"}"
        )
        XCTAssertTrue(gSet.contains("Przysiad"))
        let gSum = try s.rpc(method: "gym.summary", paramsJson: "{}")
        XCTAssertGreaterThan(gSum.count, 2)

        // 7. Bases (save, list, evaluate, saveCells)
        let bSave = try s.rpc(
            method: "bases.save",
            paramsJson: "{\"path\":\"projekty.base\",\"yaml\":\"views:\\n  - type: table\\n    name: All\\n    order:\\n      - file.name\\n      - status\\n\"}"
        )
        XCTAssertTrue(bSave.contains("\"view_count\":1"))
        XCTAssertTrue(try s.rpc(method: "bases.list", paramsJson: "{}").contains("projekty.base"))
        let bEval = try s.rpc(method: "bases.evaluate", paramsJson: "{\"path\":\"projekty.base\"}")
        XCTAssertTrue(bEval.contains("Kraków.md"), "bases.evaluate missing Kraków.md: \(bEval)")
        let bCells = try s.rpc(
            method: "bases.saveCells",
            paramsJson: "{\"pageId\":\"Projekty/Kraków.md\",\"key\":\"status\",\"value\":\"gotowe\"}"
        )
        XCTAssertTrue(bCells.contains("gotowe"))

        // 8. Graph
        let graph = try s.rpc(method: "graph.data", paramsJson: "{}")
        XCTAssertTrue(graph.contains("Łódź.md"), "graph.data missing Łódź.md: \(graph)")
        XCTAssertTrue(graph.contains("Kraków.md"), "graph.data missing Kraków.md: \(graph)")
        XCTAssertTrue(graph.contains("\"edges\""), "graph.data missing edges: \(graph)")

        // 9. Search (query, save, savedList, delete)
        let sq = try s.rpc(method: "search.query", paramsJson: "{\"query\":\"żółć\"}")
        XCTAssertTrue(sq.contains("Łódź.md"), "search.query missed Łódź.md: \(sq)")
        let ss = try s.rpc(method: "search.save", paramsJson: "{\"id\":\"s1\",\"name\":\"Łódź\",\"query\":\"żółć\"}")
        XCTAssertTrue(ss.contains("Łódź"))
        XCTAssertTrue(try s.rpc(method: "search.savedList", paramsJson: "{}").contains("s1"))
        let sd = try s.rpc(method: "search.delete", paramsJson: "{\"id\":\"s1\"}")
        XCTAssertFalse(sd.contains("\"id\":\"s1\""))

        // 10. Backups (create, list)
        let bkCreate = try s.rpc(method: "backups.create", paramsJson: "{}")
        XCTAssertGreaterThan(bkCreate.count, 2)
        let bkList = try s.rpc(method: "backups.list", paramsJson: "{}")
        XCTAssertGreaterThan(bkList.count, 2)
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

        // Polish UTF-8 note round-trip & Vim mode (`vim.feed` returns `lines` & `register`)
        vm.createNewNote(title: "Łódź", content: "Pierwsza linia\nDruga żółta linia\nTrzecia")
        vm.feedVimKeys("jdd")
        XCTAssertTrue(vm.activePageId.contains("Łódź"))
        XCTAssertEqual(vm.editorContent, "Pierwsza linia\nTrzecia")
        XCTAssertTrue(vm.vimOutputJson.contains("Druga żółta linia"))
        vm.resetVim()
        XCTAssertEqual(vm.vimOutputJson, "{}")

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
        _ = vm.holdWindow(windowId: "note-2", reason: "unsaved", dirtyPath: "Gdańsk.md")
        XCTAssertEqual(vm.windowHoldCount, 2)
        XCTAssertEqual(vm.requestWindowClose(windowId: "secondary", forceDiscard: false), .allowed)
        XCTAssertEqual(
            vm.requestWindowClose(windowId: "main", forceDiscard: false),
            .needsConfirmation(dirtyPaths: ["Łódź.md"])
        )
        // Force-closing `main` MUST preserve `note-2`'s hold!
        XCTAssertEqual(vm.requestWindowClose(windowId: "main", forceDiscard: true), .allowed)
        XCTAssertEqual(vm.windowHoldCount, 1)
        XCTAssertEqual(
            vm.requestWindowClose(windowId: "note-2", forceDiscard: false),
            .needsConfirmation(dirtyPaths: ["Gdańsk.md"])
        )
        _ = vm.releaseWindow(windowId: "note-2")
        XCTAssertEqual(vm.windowHoldCount, 0)
        XCTAssertEqual(vm.requestWindowClose(windowId: "note-2", forceDiscard: false), .allowed)

        // Agent streaming & FIFO queue (`agent_stream_*`)
        let started = vm.agentStartOrQueue(threadId: "t1", prompt: "First")
        XCTAssertTrue(started.contains("First"))
        let delta = vm.agentAppendDelta(threadId: "t1", delta: " chunk")
        XCTAssertTrue(delta.contains("chunk"))
        let queued2 = vm.agentEnqueue(threadId: "t1", prompt: "Second FIFO")
        XCTAssertTrue(queued2.contains("Second FIFO"))
        let queued3 = vm.agentEnqueue(threadId: "t1", prompt: "Third FIFO")
        XCTAssertTrue(queued3.contains("Third FIFO"))
        let finished1 = vm.agentFinishTurn(threadId: "t1")
        XCTAssertTrue(finished1.contains("Second FIFO"))
        let finished2 = vm.agentFinishTurn(threadId: "t1")
        XCTAssertTrue(finished2.contains("Third FIFO"))
        let canceled = vm.agentCancelTurn(threadId: "t1")
        XCTAssertFalse(canceled.isEmpty)

        // Locked reminder redaction (`reminders_*`)
        _ = vm.reconcileReminders(
            itemsJson: "[{\"id\":\"r1\",\"source\":\"vault\",\"title\":\"Tajne hasło\",\"body\":\"PIN 1234\",\"due_epoch_sec\":100,\"snoozed_until_sec\":0,\"dismissed\":false,\"redacted\":false}]"
        )
        let nextUnlocked = vm.nextDueReminder(nowEpochSec: 200)
        XCTAssertTrue(nextUnlocked.contains("Tajne hasło"))
        vm.lockApp()
        let nextLocked = vm.nextDueReminder(nowEpochSec: 200)
        XCTAssertTrue(nextLocked.contains("Locked"))
        XCTAssertFalse(nextLocked.contains("Tajne hasło"))
        XCTAssertFalse(nextLocked.contains("PIN 1234"))
        vm.unlockApp()

        // EN / PL / DE i18n with exact Polish CLDR plurals
        vm.setLocale(.pl)
        XCTAssertEqual(vm.translate(key: "count.tasks", count: 1), "1 zadanie")
        XCTAssertEqual(vm.translate(key: "count.tasks", count: 2), "2 zadania")
        XCTAssertEqual(vm.translate(key: "count.tasks", count: 5), "5 zadań")
        XCTAssertEqual(vm.translate(key: "count.tasks", count: 12), "12 zadań")
        XCTAssertEqual(vm.translate(key: "count.tasks", count: 23), "23 zadania")
        XCTAssertEqual(vm.label(for: .journal), "Dziennik")
        vm.setLocale(.de)
        XCTAssertEqual(vm.translate(key: "count.tasks", count: 1), "1 Aufgabe")
        XCTAssertEqual(vm.translate(key: "count.tasks", count: 5), "5 Aufgaben")
        XCTAssertEqual(vm.label(for: .journal), "Tagebuch")
        vm.setLocale(.en)
        XCTAssertEqual(vm.translate(key: "count.tasks", count: 1), "1 task")
        XCTAssertEqual(vm.translate(key: "count.tasks", count: 5), "5 tasks")
        XCTAssertEqual(vm.label(for: .journal), "Journal")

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

    func testHybridRouterStaticLinkedSymbolResolutionAndFailClosed() throws {
        XCTAssertTrue(BrulionHybridRouter.staticLinkedSentinelPath.contains("RTLD_DEFAULT"))

        let blood = try BrulionFFIBridge.openMemory()
        defer { blood.close() }
        let unattached = BrulionHybridRouter(bloodBridge: blood)
        XCTAssertFalse(unattached.isRustFfiLoaded)
        XCTAssertFalse(unattached.isRustStaticLinked)
        XCTAssertNil(unattached.rustLinkMode)

        // When libbrulion_platform_ffi.a is NOT statically linked into this test binary,
        // loadStaticLinkedRust() MUST fail honestly with .missingSymbol("brulion_ffi_abi_version").
        XCTAssertThrowsError(
            try BrulionHybridRouter.loadStaticLinkedRust(bloodBridge: blood)
        ) { error in
            guard case BrulionHybridRouterError.missingSymbol(let sym) = error else {
                XCTFail("Expected missingSymbol error when Rust staticlib is absent, got: \(error)")
                return
            }
            XCTAssertEqual(sym, "brulion_ffi_abi_version")
        }

        // attachStaticLinkedRust() also fails honestly without altering fail-closed crypto routing.
        XCTAssertThrowsError(try unattached.attachStaticLinkedRust()) { error in
            guard case BrulionHybridRouterError.missingSymbol = error else {
                XCTFail("Expected missingSymbol on attachStaticLinkedRust, got: \(error)")
                return
            }
        }
        XCTAssertFalse(unattached.isRustFfiLoaded)
        XCTAssertFalse(unattached.isRustStaticLinked)
        let lockedResp = try unattached.rpcRaw(method: "lock.status", paramsJson: "{}")
        XCTAssertTrue(BrulionFFIBridge.isFailClosedCryptoResponse(lockedResp))
    }

    func testDesktopParityNoteLifecycleRenameMoveWikilinksTrashRestoreDiskReopen() throws {
        let fm = FileManager.default
        let tempRoot = fm.temporaryDirectory.appendingPathComponent("brulion-apple-parity-disk-\(UUID().uuidString)")
        let configDir = tempRoot.appendingPathComponent("cfg")
        let dataDir = tempRoot.appendingPathComponent("data")
        let vaultDir = tempRoot.appendingPathComponent("vault")
        try fm.createDirectory(at: configDir, withIntermediateDirectories: true)
        try fm.createDirectory(at: dataDir, withIntermediateDirectories: true)
        try fm.createDirectory(at: vaultDir, withIntermediateDirectories: true)
        defer { try? fm.removeItem(at: tempRoot) }

        let s1 = try BrulionFFIBridge.openDisk(configDir: configDir.path, dataDir: dataDir.path)
        let vCreated = try s1.rpc(
            method: "vault.create",
            paramsJson: "{\"path\":\"\(BrulionFFIBridge.jsonEscape(vaultDir.path))\"}"
        )
        XCTAssertTrue(vCreated.contains("\"open\":true"), "vault.create failed: \(vCreated)")

        // Create Polish UTF-8 note (`Żółć i gęś.md`), source note, and incoming wikilink note.
        let goosePath = "Żółć i gęś.md"
        let gooseBody = "# Żółć i gęś\nTreść: zażółć gęślą jaźń — ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ.\n"
        _ = try s1.rpc(
            method: "page.create",
            paramsJson: "{\"path\":\"\(BrulionFFIBridge.jsonEscape(goosePath))\",\"content\":\"\(BrulionFFIBridge.jsonEscape(gooseBody))\"}"
        )
        _ = try s1.rpc(
            method: "page.write",
            paramsJson: "{\"pageId\":\"\(BrulionFFIBridge.jsonEscape(goosePath))\",\"content\":\"\(BrulionFFIBridge.jsonEscape(gooseBody + "Edycja: Łódź.\n"))\"}"
        )
        _ = try s1.rpc(
            method: "page.create",
            paramsJson: "{\"path\":\"Projekty/Źródłowa.md\",\"content\":\"# Źródłowa\\nTreść źródłowa: ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ\\n\"}"
        )
        _ = try s1.rpc(
            method: "page.create",
            paramsJson: "{\"path\":\"Indeks_Linków.md\",\"content\":\"# Indeks\\nOdniesienie: [[Projekty/Źródłowa]]\\n\"}"
        )

        // Rename and verify incoming wikilink rewrite.
        _ = try s1.rpc(
            method: "page.rename",
            paramsJson: "{\"pageId\":\"Projekty/Źródłowa.md\",\"newPath\":\"Projekty/Przemianowana_Żółć.md\"}"
        )
        let idxAfterRename = try s1.rpc(
            method: "page.read",
            paramsJson: "{\"pageId\":\"Indeks_Linków.md\"}"
        )
        XCTAssertTrue(
            idxAfterRename.contains("Przemianowana_Żółć"),
            "page.rename did not rewrite incoming wikilink: \(idxAfterRename)"
        )

        // Move into Archiwum folder and verify Polish UTF-8 content preserved.
        _ = try s1.rpc(
            method: "page.move",
            paramsJson: "{\"pageId\":\"Projekty/Przemianowana_Żółć.md\",\"targetFolder\":\"Archiwum\"}"
        )
        let movedRead = try s1.rpc(
            method: "page.read",
            paramsJson: "{\"pageId\":\"Archiwum/Przemianowana_Żółć.md\"}"
        )
        XCTAssertTrue(movedRead.contains("ąćęłńóśźż"), "moved note missing Polish UTF-8: \(movedRead)")

        // Linked note must be protected against orphan cleanup.trash.
        let trashLinked = try s1.rpcRaw(
            method: "cleanup.trash",
            paramsJson: "{\"path\":\"Archiwum/Przemianowana_Żółć.md\"}"
        )
        XCTAssertEqual(
            trashLinked.status,
            .rpcError,
            "cleanup.trash must refuse note with incoming wikilinks: \(trashLinked.json)"
        )

        // Trash & restore an unlinked Polish orphan note.
        _ = try s1.rpc(
            method: "page.create",
            paramsJson: "{\"path\":\"Archiwum/Do_Kosza_Żółć.md\",\"content\":\"# Do kosza\\nPrzywracana treść: zażółć gęślą jaźń\\n\"}"
        )
        let trashResp = try s1.rpc(
            method: "cleanup.trash",
            paramsJson: "{\"path\":\"Archiwum/Do_Kosza_Żółć.md\"}"
        )
        let trashObj = try parseJsonObject(trashResp)
        let entryId = try XCTUnwrap(
            (trashObj["entry_id"] as? String) ?? (trashObj["entryId"] as? String),
            "cleanup.trash missing entry_id/entryId: \(trashResp)"
        )
        let trashList = try s1.rpc(method: "trash.list", paramsJson: "{}")
        XCTAssertTrue(trashList.contains(entryId), "trash.list missing entry \(entryId): \(trashList)")

        _ = try s1.rpc(
            method: "trash.restore",
            paramsJson: "{\"entryId\":\"\(BrulionFFIBridge.jsonEscape(entryId))\"}"
        )
        s1.close()

        // Reopen from disk and verify every file persisted byte-intact.
        let s2 = try BrulionFFIBridge.openDisk(configDir: configDir.path, dataDir: dataDir.path)
        defer { s2.close() }
        let vReopened = try s2.rpc(
            method: "vault.open",
            paramsJson: "{\"path\":\"\(BrulionFFIBridge.jsonEscape(vaultDir.path))\"}"
        )
        XCTAssertTrue(vReopened.contains("\"open\":true"))

        let gooseRead = try s2.rpc(
            method: "page.read",
            paramsJson: "{\"pageId\":\"\(BrulionFFIBridge.jsonEscape(goosePath))\"}"
        )
        XCTAssertTrue(gooseRead.contains("zażółć gęślą jaźń"))
        XCTAssertTrue(gooseRead.contains("ĄĆĘŁŃÓŚŹŻ"))
        XCTAssertTrue(gooseRead.contains("Edycja: Łódź."))

        let movedAfterReopen = try s2.rpc(
            method: "page.read",
            paramsJson: "{\"pageId\":\"Archiwum/Przemianowana_Żółć.md\"}"
        )
        XCTAssertTrue(movedAfterReopen.contains("Treść źródłowa: ąćęłńóśźż"))

        let restoredAfterReopen = try s2.rpc(
            method: "page.read",
            paramsJson: "{\"pageId\":\"Archiwum/Do_Kosza_Żółć.md\"}"
        )
        XCTAssertTrue(restoredAfterReopen.contains("Przywracana treść: zażółć gęślą jaźń"))

        let idxAfterReopen = try s2.rpc(
            method: "page.read",
            paramsJson: "{\"pageId\":\"Indeks_Linków.md\"}"
        )
        XCTAssertTrue(idxAfterReopen.contains("Przemianowana_Żółć"))
    }

    @MainActor
    func testDirtyBufferAndPolishImeCompositionProtection() throws {
        let bridge = try BrulionFFIBridge.openMemory()
        defer { bridge.close() }
        _ = try bridge.rpc(method: "vault.create", paramsJson: "{\"path\":\"/brulion-apple-ime\"}")
        let initialBody = "# Powitanie\nStan początkowy.\n"
        _ = try bridge.rpc(
            method: "page.create",
            paramsJson: "{\"path\":\"Welcome.md\",\"content\":\"\(BrulionFFIBridge.jsonEscape(initialBody))\"}"
        )
        _ = try bridge.rpc(
            method: "page.create",
            paramsJson: "{\"path\":\"Druga.md\",\"content\":\"# Druga strona\\nTreść drugiej strony.\\n\"}"
        )

        let vm = BrulionViewModel(bridge: bridge, autoBootstrap: false)
        vm.activePageId = "Welcome.md"
        XCTAssertTrue(vm.reloadActivePageIfClean())
        XCTAssertEqual(vm.editorContent, initialBody)
        XCTAssertFalse(vm.isDirty)

        // 1. Active Polish IME composition on a CLEAN buffer must block background reload clobbering.
        vm.beginImeComposition()
        XCTAssertTrue(vm.isImeComposing)
        _ = try bridge.rpc(
            method: "page.write",
            paramsJson: "{\"pageId\":\"Welcome.md\",\"content\":\"# EXTERNAL_OVERWRITE\\n\"}"
        )
        XCTAssertFalse(
            vm.reloadActivePageIfClean(),
            "reloadActivePageIfClean must not overwrite editor while IME dead-key/marked-text composition is active"
        )
        XCTAssertEqual(vm.editorContent, initialBody)

        // Once IME composition ends on a clean buffer, reload succeeds.
        vm.endImeComposition()
        XCTAssertFalse(vm.isImeComposing)
        XCTAssertTrue(vm.reloadActivePageIfClean())
        XCTAssertEqual(vm.editorContent, "# EXTERNAL_OVERWRITE\n")

        // 2. Dirty buffer with Polish NFC + NFD text must never be overwritten by reload or background tasks.add.
        let nfdDraft = "# Zażółć gęślą jaźń\na\u{0328} z\u{0307} o\u{0301} — ĄĆĘŁŃÓŚŹŻ nieutracony szkic\n"
        vm.editorContent = nfdDraft
        vm.markEditorDirty()
        XCTAssertTrue(vm.isDirty)
        XCTAssertEqual(
            vm.requestWindowClose(windowId: "main", forceDiscard: false),
            .needsConfirmation(dirtyPaths: ["Welcome.md"])
        )

        _ = try bridge.rpc(
            method: "page.write",
            paramsJson: "{\"pageId\":\"Welcome.md\",\"content\":\"# CLOBBER_ATTEMPT\\n\"}"
        )
        XCTAssertFalse(vm.reloadActivePageIfClean(), "reloadActivePageIfClean must never overwrite dirty buffer")
        XCTAssertEqual(vm.editorContent, nfdDraft)

        // Adding a task targeting today's journal while editing a dirty regular note leaves the dirty note intact.
        vm.newTaskText = "Zadanie poboczne żółć"
        vm.addTask()
        XCTAssertTrue(vm.isDirty, "addTask to journal must preserve dirty state on Welcome.md")
        XCTAssertEqual(vm.editorContent, nfdDraft, "addTask must never clobber dirty editorContent")

        // Adding a task explicitly targeting the currently dirty activePageId flushes edits first so BOTH survive!
        vm.newTaskText = "Zadanie na bieżącej stronie"
        vm.addTask(pageId: "Welcome.md")
        XCTAssertFalse(vm.isDirty)
        XCTAssertTrue(vm.editorContent.contains("nieutracony szkic"))
        XCTAssertTrue(vm.editorContent.contains("Zadanie na bieżącej stronie"))

        // 3. Switching pages while dirty must flush unsaved edits to disk instead of silently discarding them.
        let switchDraft = "# Welcome po edycji\nZapisane automatycznie przy zmianie strony: ąćęłńóśźż.\n"
        vm.editorContent = switchDraft
        vm.markEditorDirty()
        vm.navigate(to: .page, pagePath: "Druga.md")
        XCTAssertEqual(vm.activePageId, "Druga.md")
        XCTAssertTrue(vm.editorContent.contains("Treść drugiej strony."))
        let welcomePersisted = try bridge.rpc(method: "page.read", paramsJson: "{\"pageId\":\"Welcome.md\"}")
        XCTAssertTrue(
            welcomePersisted.contains("Zapisane automatycznie przy zmianie strony: ąćęłńóśźż."),
            "Switching pages silently lost dirty edits on Welcome.md: \(welcomePersisted)"
        )

        // 4. Creating a new note while dirty must flush the previous page's edits first.
        let beforeNewNoteDraft = "# Druga po edycji\nZapisane przed nową notatką: Łódź.\n"
        vm.editorContent = beforeNewNoteDraft
        vm.markEditorDirty()
        vm.createNewNote(title: "Trzecia_Żółć", content: "# Trzecia\nNowa treść.\n")
        XCTAssertEqual(vm.activePageId, "Trzecia_Żółć.md")
        XCTAssertFalse(vm.isDirty)
        let drugaPersisted = try bridge.rpc(method: "page.read", paramsJson: "{\"pageId\":\"Druga.md\"}")
        XCTAssertTrue(
            drugaPersisted.contains("Zapisane przed nową notatką: Łódź."),
            "createNewNote silently lost dirty edits on Druga.md: \(drugaPersisted)"
        )
    }

    @MainActor
    func testEncryptedNoteAndAppLockUxFailClosedAndLiveHybrid() throws {
        let blood = try BrulionFFIBridge.openMemory()
        defer { blood.close() }
        let router = BrulionHybridRouter(bloodBridge: blood)
        let vm = BrulionViewModel(bridge: blood, hybridRouter: router, autoBootstrap: false)
        _ = try blood.rpc(method: "vault.create", paramsJson: "{\"path\":\"/brulion-apple-sec\"}")
        vm.createNewNote(title: "Sekret_Żółć", content: "# Sekret\nTajna treść: zażółć gęślą jaźń.\n")

        // Without Rust FFI attached, crypto/lock operations MUST fail closed with delegate_rust_ffi
        // and NEVER leak PIN or passphrase into statusMessage or VoiceOver announcements.
        let secretPin = "739152"
        let secretPassword = "TajneHasłoNotatki!2026"

        if case .delegateRustFfi = vm.encryptActiveNote(password: secretPassword) {
            // Expected fail-closed outcome
        } else {
            XCTFail("encryptActiveNote must fail closed with delegate_rust_ffi without Rust FFI")
        }
        XCTAssertFalse(vm.statusMessage.contains(secretPassword))
        XCTAssertFalse(vm.lastVoiceOverAnnouncement.contains(secretPassword))

        if case .delegateRustFfi = vm.configureAppLock(pin: secretPin) {
            // Expected fail-closed outcome
        } else {
            XCTFail("configureAppLock must fail closed with delegate_rust_ffi without Rust FFI")
        }
        XCTAssertFalse(vm.statusMessage.contains(secretPin))
        XCTAssertFalse(vm.lastVoiceOverAnnouncement.contains(secretPin))

        vm.lockApp()
        XCTAssertTrue(vm.appLocked)
        if case .delegateRustFfi = vm.unlockAppWithPin(secretPin) {
            // Expected fail-closed outcome
        } else {
            XCTFail("unlockAppWithPin must fail closed with delegate_rust_ffi without Rust FFI")
        }
        XCTAssertTrue(vm.appLocked, "Failed fail-closed unlock must keep appLocked == true")
        XCTAssertFalse(vm.statusMessage.contains(secretPin))
        XCTAssertFalse(vm.lastVoiceOverAnnouncement.contains(secretPin))

        // Live hybrid Rust FFI round-trip when BRULION_RUST_FFI_LIB is supplied.
        let env = ProcessInfo.processInfo.environment
        if let libPath = env[BrulionHybridRouter.rustLibEnvVar],
           !libPath.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        {
            let liveRouter = try BrulionHybridRouter.loadRust(libraryPath: libPath, bloodBridge: blood)
            defer { liveRouter.detachRust() }
            let created = try liveRouter.callRustRaw(
                method: "vault.create",
                paramsJson: "{\"name\":\"AppleSec\",\"path\":\"/swift-apple-sec\"}"
            )
            XCTAssertEqual(created.status, .ok)
            let pCreated = try liveRouter.callRustRaw(
                method: "page.create",
                paramsJson: "{\"title\":\"Sekret_Żółć\"}"
            )
            XCTAssertEqual(pCreated.status, .ok)
            let pageId = try extractJsonStringField(pCreated.json, key: "id")
            _ = try liveRouter.callRustRaw(
                method: "page.write",
                paramsJson: "{\"pageId\":\"\(BrulionFFIBridge.jsonEscape(pageId))\",\"content\":\"# Sekret\\nZażółć gęślą jaźń!\"}"
            )

            vm.attachHybridRouter(liveRouter)
            vm.activePageId = pageId
            XCTAssertTrue(vm.isRustCryptoAttached)

            let encOut = vm.encryptActiveNote(password: secretPassword)
            XCTAssertTrue(encOut.isSuccess, "Live encryptActiveNote failed: \(encOut)")
            if case .succeeded(let encJson) = encOut {
                XCTAssertTrue(encJson.contains(".mdenc"), "Expected .mdenc pageId: \(encJson)")
            }
            XCTAssertFalse(vm.lastVoiceOverAnnouncement.contains(secretPassword))

            let cfgOut = vm.configureAppLock(pin: secretPin)
            XCTAssertTrue(cfgOut.isSuccess, "Live configureAppLock failed: \(cfgOut)")
            vm.lockApp()
            XCTAssertTrue(vm.appLocked)

            let badUnlock = vm.unlockAppWithPin("000000")
            XCTAssertTrue(vm.appLocked, "Wrong PIN must keep App Lock active: \(badUnlock)")
            XCTAssertFalse(vm.lastVoiceOverAnnouncement.contains("000000"))

            let goodUnlock = vm.unlockAppWithPin(secretPin)
            XCTAssertTrue(goodUnlock.isSuccess, "Correct PIN unlock failed: \(goodUnlock)")
            XCTAssertFalse(vm.appLocked)
            XCTAssertFalse(vm.lastVoiceOverAnnouncement.contains(secretPin))
        }
    }

    @MainActor
    func testLiveThemeAndTrilingualVoiceOverAccessibilityParity() throws {
        let vm = BrulionViewModel(bridge: nil, autoBootstrap: false)
        vm.bootstrap(vaultPath: "/brulion-apple-theme-a11y")

        // Live theme switching: Nocny 2 <-> Papier 2
        XCTAssertTrue(vm.isDarkMode)
        XCTAssertEqual(vm.palette.surfaceName, "nocny2")
        XCTAssertEqual(vm.palette.bgHex, 0x000000)

        vm.setTheme(isDark: false)
        XCTAssertFalse(vm.isDarkMode)
        XCTAssertEqual(vm.palette.surfaceName, "papier2")
        XCTAssertEqual(vm.palette.bgHex, 0xfbfcfd)
        XCTAssertTrue(vm.uiStateJson.contains("papier2"))
        XCTAssertFalse(vm.lastVoiceOverAnnouncement.isEmpty)

        vm.setTheme(isDark: true)
        XCTAssertTrue(vm.isDarkMode)
        XCTAssertEqual(vm.palette.surfaceName, "nocny2")
        XCTAssertTrue(vm.uiStateJson.contains("nocny2"))

        // Live EN -> PL -> DE switching across ALL VoiceOver strings, destinations, groups, settings, auxiliaries.
        for loc in [BrulionLocale.en, BrulionLocale.pl, BrulionLocale.de] {
            vm.setLocale(loc)
            XCTAssertEqual(vm.locale, loc)

            for key in BrulionA11yString.allCases {
                let text = vm.a11y(key)
                XCTAssertFalse(text.isEmpty, "Empty a11y string for \(key.rawValue) in \(loc.rawValue)")
                XCTAssertNotEqual(text, key.rawValue, "Raw key leak for \(key.rawValue) in \(loc.rawValue)")
                XCTAssertFalse(text.contains("{"), "Unresolved placeholder in \(key.rawValue) (\(loc.rawValue)): \(text)")
            }
            for dest in DestinationKind.allCases {
                let label = vm.label(for: dest)
                XCTAssertFalse(label.isEmpty)
                XCTAssertNotEqual(label, dest.i18nKey)
            }
            for group in DestinationGroup.allCases {
                XCTAssertFalse(group.localizedTitle(for: loc).isEmpty)
            }
            for section in SettingsSectionId.allCases {
                XCTAssertFalse(section.localizedTitle(for: loc).isEmpty)
            }
            for aux in AuxiliaryViewKind.allCases {
                XCTAssertFalse(aux.localizedTitle(for: loc).isEmpty)
            }
        }

        // Verify exact Polish VoiceOver strings & diacritics intact.
        vm.setLocale(.pl)
        XCTAssertEqual(vm.a11y(.pageEditor), "Edytor notatek Markdown")
        XCTAssertEqual(vm.a11y(.toolbarCommandPalette), "Otwórz paletę poleceń")
        XCTAssertEqual(vm.a11y(.settingsLockAppButton), "Zablokuj aplikację")
        XCTAssertEqual(SettingsSectionId.appearance.localizedTitle(for: .pl), "Wygląd")
        XCTAssertEqual(SettingsSectionId.security.localizedTitle(for: .pl), "Bezpieczeństwo")
        XCTAssertEqual(AuxiliaryViewKind.backupsView.localizedTitle(for: .pl), "Kopie zapasowe")
        XCTAssertTrue(vm.a11y(.auxStartNewPolishNoteButton).contains("ąćęłńóśźż"))
        XCTAssertTrue(vm.a11y(.hintEditorIme).contains("ĄĆĘŁŃÓŚŹŻ"))

        // Verify German VoiceOver strings update live.
        vm.setLocale(.de)
        XCTAssertEqual(vm.a11y(.pageEditor), "Markdown-Notizeditor")
        XCTAssertEqual(SettingsSectionId.security.localizedTitle(for: .de), "Sicherheit")
        XCTAssertEqual(AuxiliaryViewKind.backupsView.localizedTitle(for: .de), "Sicherungen")
    }

    func testDesktopParityTasksCalendarTemplatesSearchBackupLocalSync() throws {
        let fm = FileManager.default
        let tempRoot = fm.temporaryDirectory.appendingPathComponent("brulion-apple-features-\(UUID().uuidString)")
        let configDir = tempRoot.appendingPathComponent("cfg")
        let dataDir = tempRoot.appendingPathComponent("data")
        let vaultDir = tempRoot.appendingPathComponent("vault")
        let syncDir = tempRoot.appendingPathComponent("sync-remote")
        try fm.createDirectory(at: configDir, withIntermediateDirectories: true)
        try fm.createDirectory(at: dataDir, withIntermediateDirectories: true)
        try fm.createDirectory(at: vaultDir, withIntermediateDirectories: true)
        try fm.createDirectory(at: syncDir, withIntermediateDirectories: true)
        defer { try? fm.removeItem(at: tempRoot) }

        let s = try BrulionFFIBridge.openDisk(configDir: configDir.path, dataDir: dataDir.path)
        defer { s.close() }
        _ = try s.rpc(
            method: "vault.create",
            paramsJson: "{\"path\":\"\(BrulionFFIBridge.jsonEscape(vaultDir.path))\"}"
        )

        // 1. Tasks (includeDone filtering & completion toggle)
        _ = try s.rpc(
            method: "page.create",
            paramsJson: "{\"path\":\"Plan_Zadań.md\",\"content\":\"# Plan\\n- [ ] Otwarte zadanie żółć 📅 2026-12-29\\n- [x] Zakończone zadanie łódź\\n\"}"
        )
        let openOnly = try s.rpc(method: "tasks.list", paramsJson: "{\"includeDone\":false}")
        XCTAssertTrue(openOnly.contains("Otwarte zadanie żółć"))
        XCTAssertFalse(openOnly.contains("Zakończone zadanie łódź"))

        let withDone = try s.rpc(method: "tasks.list", paramsJson: "{\"includeDone\":true}")
        XCTAssertTrue(withDone.contains("Otwarte zadanie żółć"))
        XCTAssertTrue(withDone.contains("Zakończone zadanie łódź"))

        let toggled = try s.rpc(method: "tasks.toggle", paramsJson: "{\"pageId\":\"Plan_Zadań.md\",\"lineIdx\":1}")
        XCTAssertTrue(toggled.contains("\"completed\":true"), "tasks.toggle failed: \(toggled)")

        // 2. Calendar dated events
        let calRange = try s.rpc(
            method: "calendar.range",
            paramsJson: "{\"start\":\"2026-12-01\",\"end\":\"2026-12-31\"}"
        )
        XCTAssertTrue(calRange.contains("2026-12-29"), "calendar.range missing dated Polish task: \(calRange)")

        // 3. Templates: saveFromPage -> list -> createPage -> insert
        _ = try s.rpc(
            method: "page.create",
            paramsJson: "{\"path\":\"Wzór_Notatki.md\",\"content\":\"# {{title}}\\nSzablon polski: ąćęłńóśźż\\n\"}"
        )
        _ = try s.rpc(
            method: "templates.saveFromPage",
            paramsJson: "{\"sourcePath\":\"Wzór_Notatki.md\",\"templateName\":\"Spotkanie_Żółć\"}"
        )
        let tplList = try s.rpc(method: "templates.list", paramsJson: "{}")
        XCTAssertTrue(tplList.contains("Spotkanie_Żółć"), "templates.list missing template: \(tplList)")

        _ = try s.rpc(
            method: "templates.createPage",
            paramsJson: "{\"templatePath\":\"Templates/Spotkanie_Żółć.md\",\"targetPath\":\"Notatka_Z_Szablonu.md\",\"title\":\"Narada Łódź\"}"
        )
        let fromTpl = try s.rpc(method: "page.read", paramsJson: "{\"pageId\":\"Notatka_Z_Szablonu.md\"}")
        XCTAssertTrue(fromTpl.contains("Narada Łódź"))
        XCTAssertTrue(fromTpl.contains("ąćęłńóśźż"))

        let tplInsert = try s.rpc(
            method: "templates.insert",
            paramsJson: "{\"templatePath\":\"Templates/Spotkanie_Żółć.md\",\"title\":\"Wstawka\"}"
        )
        XCTAssertTrue(tplInsert.contains("Wstawka"))

        // 4. Polish diacritics search
        let searchHits = try s.rpc(method: "search.query", paramsJson: "{\"query\":\"Narada Łódź\"}")
        XCTAssertTrue(searchHits.contains("Notatka_Z_Szablonu.md"), "Polish diacritics search missed note: \(searchHits)")

        // 5. Backup create + overwrite + backups.restore round-trip
        _ = try s.rpc(
            method: "page.create",
            paramsJson: "{\"path\":\"Kopia_Żółć.md\",\"content\":\"# Oryginał\\nStan przed kopią: ąćęłńóśźż\\n\"}"
        )
        let bkCreate = try s.rpc(method: "backups.create", paramsJson: "{}")
        let bkObj = try parseJsonObject(bkCreate)
        let backupId = try XCTUnwrap(
            (bkObj["id"] as? String) ?? (bkObj["backup_id"] as? String),
            "backups.create missing id/backup_id: \(bkCreate)"
        )
        _ = try s.rpc(
            method: "page.write",
            paramsJson: "{\"pageId\":\"Kopia_Żółć.md\",\"content\":\"# OVERWRITTEN_BEFORE_RESTORE\\n\"}"
        )
        _ = try s.rpc(
            method: "backups.restore",
            paramsJson: "{\"backupId\":\"\(BrulionFFIBridge.jsonEscape(backupId))\"}"
        )
        let restored = try s.rpc(method: "page.read", paramsJson: "{\"pageId\":\"Kopia_Żółć.md\"}")
        XCTAssertFalse(restored.contains("OVERWRITTEN_BEFORE_RESTORE"))
        XCTAssertTrue(restored.contains("Stan przed kopią: ąćęłńóśźż"))

        // 6. Local folder sync round-trip
        let syncParams = "{\"backend\":\"local\",\"target\":\"\(BrulionFFIBridge.jsonEscape(syncDir.path))\",\"enabled\":true}"
        let syncStatus = try s.rpc(method: "sync.status", paramsJson: syncParams)
        XCTAssertFalse(syncStatus.isEmpty)
        let syncTrigger = try s.rpc(method: "sync.trigger", paramsJson: syncParams)
        XCTAssertFalse(syncTrigger.isEmpty)
    }

    @MainActor
    func testAuxiliaryOverlayEscapeDismissalAndNavigationRestoration() {
        let vm = BrulionViewModel(bridge: nil, autoBootstrap: false)
        vm.bootstrap(vaultPath: "/brulion-apple-escape")

        // Navigate to a non-default destination, open each auxiliary dialog, dismiss via Escape helper.
        vm.navigate(to: .graph)
        XCTAssertEqual(vm.selectedDestination, .graph)
        XCTAssertFalse(vm.dismissActiveOverlay(), "Nothing open -> dismissActiveOverlay returns false")

        for aux in AuxiliaryViewKind.allCases {
            vm.openAuxiliary(aux)
            XCTAssertEqual(vm.activeAuxiliaryView, aux)
            XCTAssertEqual(vm.destinationBeforeAuxiliary, .graph)
            XCTAssertTrue(vm.dismissActiveOverlay(), "Escape dismissal must close \(aux.rawValue)")
            XCTAssertNil(vm.activeAuxiliaryView)
            XCTAssertNil(vm.destinationBeforeAuxiliary)
            XCTAssertEqual(vm.selectedDestination, .graph, "Closing \(aux.rawValue) must restore navigation state")
        }

        // Command palette Escape dismissal
        vm.openCommandPalette()
        XCTAssertTrue(vm.showCommandPalette)
        XCTAssertTrue(vm.dismissActiveOverlay())
        XCTAssertFalse(vm.showCommandPalette)
        XCTAssertEqual(vm.selectedDestination, .graph)

        // Quit confirmation sheet Escape dismissal has highest priority
        vm.showQuitConfirmation = true
        XCTAssertTrue(vm.dismissActiveOverlay())
        XCTAssertFalse(vm.showQuitConfirmation)
    }

    @MainActor
    func testVoiceOverAnnouncementHelperRedactsSecretsAndPinPassphrases() {
        // Direct sanitizer checks: explicit candidate secrets, JSON credentials, plaintext PIN/password patterns.
        let s1 = BrulionVoiceOverAnnouncer.sanitizeAnnouncement(
            "Unlock failed for PIN 987654",
            secretCandidates: ["987654"]
        )
        XCTAssertFalse(s1.contains("987654"), "PIN must never be emitted to VoiceOver: \(s1)")
        XCTAssertTrue(s1.contains("[redacted]"))

        let s2 = BrulionVoiceOverAnnouncer.sanitizeAnnouncement(
            "{\"error\":\"bad\",\"password\":\"TajneHasło!2026\",\"pin\":\"4321\",\"passphrase\":\"zażółć\"}"
        )
        XCTAssertFalse(s2.contains("TajneHasło!2026"))
        XCTAssertFalse(s2.contains("4321"))
        XCTAssertFalse(s2.contains("zażółć"))

        let s3 = BrulionVoiceOverAnnouncer.sanitizeAnnouncement(
            "Failed with hasło: Sekret123 and Passwort=Geheim99"
        )
        XCTAssertFalse(s3.contains("Sekret123"))
        XCTAssertFalse(s3.contains("Geheim99"))

        // Announcer records sanitized non-empty announcements and drops whitespace-only input.
        let announcer = BrulionVoiceOverAnnouncer()
        XCTAssertEqual(announcer.announce("   \n  "), "")
        XCTAssertTrue(announcer.announcementHistory.isEmpty)

        let emitted = announcer.announce(
            "Saved Żółć.md (token=supersecret)",
            highPriority: true,
            secretCandidates: ["supersecret"]
        )
        XCTAssertTrue(emitted.contains("Żółć.md"))
        XCTAssertFalse(emitted.contains("supersecret"))
        XCTAssertEqual(announcer.lastAnnouncement, emitted)
        XCTAssertEqual(announcer.announcementHistory.count, 1)

        // Live ViewModel save + App Lock lock/unlock transitions emit VoiceOver announcements without secrets.
        let vm = BrulionViewModel(bridge: nil, autoBootstrap: false)
        vm.bootstrap(vaultPath: "/brulion-apple-vo")
        vm.saveActiveNote()
        XCTAssertTrue(vm.lastVoiceOverAnnouncement.contains("Welcome.md"))

        vm.lockApp()
        XCTAssertEqual(vm.lastVoiceOverAnnouncement, vm.a11y(.announceAppLocked))
        vm.unlockApp()
        XCTAssertEqual(vm.lastVoiceOverAnnouncement, vm.a11y(.announceAppUnlocked))
    }

    @MainActor
    func testTypedDomainModelsDecodeLiveBloodAndPolishUtf8() throws {
        let bridge = try BrulionFFIBridge.openMemory()
        defer { bridge.close() }
        let vm = BrulionViewModel(bridge: bridge, autoBootstrap: false)
        _ = try bridge.rpc(method: "vault.create", paramsJson: "{\"path\":\"/brulion-apple-typed\"}")

        // Seed Polish UTF-8 notes across nested folders, links, tags, tasks, flashcards, bases, canvas.
        _ = try bridge.rpc(
            method: "page.create",
            paramsJson: "{\"path\":\"Projekty/Łódź.md\",\"content\":\"# Łódź\\nZażółć gęślą jaźń — ąćęłńóśźż #żółć\\nZobacz [[Projekty/Kraków]].\\n- [ ] Kupić żółtą kredę 📅 2026-12-28\\n\"}"
        )
        _ = try bridge.rpc(
            method: "page.create",
            paramsJson: "{\"path\":\"Projekty/Kraków.md\",\"content\":\"# Kraków\\nPołączona z [[Projekty/Łódź]] #żółć\\nstatus:: gotowe\\n\"}"
        )
        _ = try bridge.rpc(
            method: "page.create",
            paramsJson: "{\"path\":\"Fiszki.md\",\"content\":\"#fiszki/swift\\nCo to jest ARC? :: Automatyczne zliczanie referencji ąćęłńóśźż\\n\"}"
        )
        _ = try bridge.rpc(
            method: "bases.save",
            paramsJson: "{\"path\":\"projekty.base\",\"yaml\":\"views:\\n  - type: table\\n    name: Tabela\\n    order:\\n      - file.name\\n      - status\\n\"}"
        )
        _ = try bridge.rpc(
            method: "canvas.save",
            paramsJson: "{\"path\":\"Tablica_Łódź.canvas\",\"json\":\"{\\\"nodes\\\":[{\\\"id\\\":\\\"n1\\\",\\\"type\\\":\\\"text\\\",\\\"x\\\":10,\\\"y\\\":20,\\\"width\\\":200,\\\"height\\\":100,\\\"text\\\":\\\"Węzeł żółć\\\"},{\\\"id\\\":\\\"n2\\\",\\\"type\\\":\\\"file\\\",\\\"x\\\":260,\\\"y\\\":20,\\\"width\\\":200,\\\"height\\\":100,\\\"file\\\":\\\"Projekty/Łódź.md\\\"}],\\\"edges\\\":[{\\\"id\\\":\\\"e1\\\",\\\"fromNode\\\":\\\"n1\\\",\\\"toNode\\\":\\\"n2\\\",\\\"label\\\":\\\"łączy\\\"}]}\"}"
        )

        vm.refreshMetadata()
        XCTAssertNil(vm.vaultTree.decodeError)
        XCTAssertTrue(vm.vaultTree.folderPaths.contains("Projekty"))
        XCTAssertTrue(vm.vaultTree.allPages.contains(where: { $0.path == "Projekty/Łódź.md" && $0.title == "Łódź" }))

        // All Pages
        vm.loadDestinationData(.allPages)
        XCTAssertNil(vm.allPagesError)
        let lodzMeta = try XCTUnwrap(vm.allPages.first(where: { $0.path == "Projekty/Łódź.md" }))
        XCTAssertEqual(lodzMeta.folder, "Projekty")
        XCTAssertGreaterThan(lodzMeta.wordCount, 0)
        XCTAssertEqual(lodzMeta.taskCount, 1)

        // Tags
        vm.loadDestinationData(.tags)
        XCTAssertNil(vm.tagsError)
        let zolcTag = try XCTUnwrap(vm.tags.first(where: { $0.tag.contains("żółć") }))
        XCTAssertGreaterThanOrEqual(zolcTag.pageCount, 2)
        XCTAssertTrue(zolcTag.pageIds.contains("Projekty/Łódź.md"))

        // Calendar
        vm.calendarStartDate = "2026-12-01"
        vm.calendarEndDate = "2026-12-31"
        vm.loadDestinationData(.calendar)
        XCTAssertNil(vm.calendarError)
        XCTAssertTrue(vm.calendarItems.contains(where: { $0.date == "2026-12-28" && $0.title.contains("żółtą kredę") }))

        // Flashcards
        vm.loadDestinationData(.flashcards)
        XCTAssertNil(vm.flashcardsError)
        let dueCard = try XCTUnwrap(vm.dueFlashcards.first(where: { $0.question.contains("ARC") }))
        XCTAssertTrue(dueCard.answer.contains("ąćęłńóśźż"))

        // Habits
        vm.createHabit(name: "Śpiew", schedule: "daily")
        XCTAssertNil(vm.habitsError)
        XCTAssertTrue(vm.habits.contains(where: { $0.name == "Śpiew" }))

        // Gym
        vm.logGymSet(exercise: "Przysiad", weightKg: 100.0, sets: 5, reps: 5, date: "2026-12-26")
        XCTAssertNil(vm.gymError)
        XCTAssertGreaterThanOrEqual(vm.gymSummary.sessionCount, 1)
        XCTAssertGreaterThan(vm.gymSummary.totalTonnageKg, 0)

        // Canvas
        vm.loadDestinationData(.canvas)
        XCTAssertNil(vm.canvasError)
        XCTAssertTrue(vm.canvasFiles.contains(where: { $0.path == "Tablica_Łódź.canvas" }))
        let doc = try XCTUnwrap(vm.activeCanvasDocument)
        XCTAssertEqual(doc.nodes.count, 2)
        XCTAssertEqual(doc.edges.count, 1)
        XCTAssertTrue(doc.nodes.contains(where: { $0.text.contains("Węzeł żółć") }))

        // Bases
        vm.loadDestinationData(.bases)
        XCTAssertNil(vm.basesError)
        XCTAssertTrue(vm.baseFiles.contains(where: { $0.path == "projekty.base" }))
        let baseEval = try XCTUnwrap(vm.activeBaseResult)
        XCTAssertFalse(baseEval.columns.isEmpty)
        XCTAssertTrue(baseEval.rows.contains(where: { $0.path == "Projekty/Kraków.md" }))

        // Graph
        vm.loadDestinationData(.graph)
        XCTAssertNil(vm.graphError)
        XCTAssertTrue(vm.graphData.nodes.contains(where: { $0.id == "Projekty/Łódź.md" }))
        XCTAssertTrue(vm.graphData.nodes.contains(where: { $0.id == "Projekty/Kraków.md" }))
        XCTAssertFalse(vm.graphData.edges.isEmpty)

        // Code & Tools: Attachments, Agents, Projects, Extensions, PDF, WebViewer
        vm.loadDestinationData(.attachments)
        XCTAssertNil(vm.attachmentsError)
        vm.loadDestinationData(.agents)
        XCTAssertNil(vm.agentsError)
        _ = vm.agentStartOrQueue(threadId: "t-typed", prompt: "Zapytanie żółć")
        XCTAssertNil(vm.agentStreamError)
        XCTAssertEqual(vm.agentStreamState.threadId, "t-typed")
        XCTAssertEqual(vm.agentStreamState.activePrompt, "Zapytanie żółć")
        _ = vm.agentEnqueue(threadId: "t-typed", prompt: "Kolejka FIFO")
        XCTAssertEqual(vm.agentStreamState.queue.count, 1)
        XCTAssertEqual(vm.agentStreamState.queue.first?.text, "Kolejka FIFO")

        vm.loadDestinationData(.projects)
        XCTAssertNil(vm.projectsError)
        vm.loadDestinationData(.extensions)
        XCTAssertNil(vm.extensionsError)
        vm.inspectPdf(path: "Dokument_Łódź.pdf")
        XCTAssertNil(vm.pdfError)
        XCTAssertTrue(vm.pdfStatus.path.contains("Dokument"))
        vm.checkWebViewerUrl("https://example.com")
        XCTAssertNil(vm.webViewerError)
        XCTAssertEqual(vm.webViewerStatus.errorCode, "host_tls_required")

        // Backups, Logs, IO Formats, Reminders, Vim, Inspector UI State
        vm.createBackup()
        XCTAssertNil(vm.backupsError)
        XCTAssertFalse(vm.backups.isEmpty)
        vm.fetchDiagnosticLogs()
        XCTAssertNil(vm.logsError)
        vm.refreshIoFormats()
        XCTAssertNil(vm.ioFormatsError)
        XCTAssertFalse(vm.ioFormats.isEmpty)
        vm.fetchRemindersStatus()
        XCTAssertGreaterThanOrEqual(vm.remindersStatus.dismissedCount, 0)
        vm.openNote(path: "Projekty/Łódź.md")
        vm.feedVimKeys("jdd")
        XCTAssertFalse(vm.vimStatus.mode.isEmpty)
        XCTAssertGreaterThan(vm.vimStatus.lineCount, 0)
        vm.refreshUiState()
        XCTAssertFalse(vm.uiStateSummary.surface.isEmpty)
    }

    @MainActor
    func testSidebarTreeNoteSelectionTaskToggleAndSearchHitOpening() throws {
        let bridge = try BrulionFFIBridge.openMemory()
        defer { bridge.close() }
        let vm = BrulionViewModel(bridge: bridge, autoBootstrap: false)
        _ = try bridge.rpc(method: "vault.create", paramsJson: "{\"path\":\"/brulion-apple-interactive\"}")
        _ = try bridge.rpc(
            method: "page.create",
            paramsJson: "{\"path\":\"Praca/Zespół/Plan_Łódź.md\",\"content\":\"# Plan Łódź\\nUnikalne hasło: zażółć gęślą jaźń\\n- [ ] Zakończyć migrację SwiftUI\\n\"}"
        )
        _ = try bridge.rpc(
            method: "page.create",
            paramsJson: "{\"path\":\"Start.md\",\"content\":\"# Start\\n\"}"
        )

        // 1. Hierarchical sidebar folder tree decoding & clicking a nested note opens it.
        vm.refreshMetadata()
        let pracaFolder = try XCTUnwrap(vm.vaultTree.folders.first(where: { $0.path == "Praca" }))
        XCTAssertEqual(pracaFolder.totalPageCount, 1)
        let zespolFolder = try XCTUnwrap(pracaFolder.folders.first(where: { $0.path == "Praca/Zespół" }))
        let nestedPage = try XCTUnwrap(zespolFolder.pages.first(where: { $0.path == "Praca/Zespół/Plan_Łódź.md" }))
        XCTAssertEqual(nestedPage.title, "Plan_Łódź")

        let expandedRows = vm.vaultTree.flattenedRows(collapsedFolders: [])
        XCTAssertTrue(expandedRows.contains(where: { $0.id == "page:Praca/Zespół/Plan_Łódź.md" && $0.depth == 2 }))
        let collapsedRows = vm.vaultTree.flattenedRows(collapsedFolders: ["Praca"])
        XCTAssertFalse(collapsedRows.contains(where: { $0.id == "page:Praca/Zespół/Plan_Łódź.md" }))

        vm.openNote(path: nestedPage.path)
        XCTAssertEqual(vm.selectedDestination, .page)
        XCTAssertEqual(vm.activePageId, "Praca/Zespół/Plan_Łódź.md")
        XCTAssertTrue(vm.editorContent.contains("zażółć gęślą jaźń"))

        // 2. Real per-task checkbox toggle wired to tasks.toggle.
        vm.loadDestinationData(.tasks)
        let taskBefore = try XCTUnwrap(vm.tasks.first(where: { $0.text.contains("Zakończyć migrację SwiftUI") }))
        XCTAssertFalse(taskBefore.isDone)
        vm.toggleTask(pageId: taskBefore.path, lineIdx: taskBefore.lineIdx)
        let taskAfter = try XCTUnwrap(vm.tasks.first(where: { $0.id == taskBefore.id }))
        XCTAssertTrue(taskAfter.isDone, "tasks.toggle must flip decoded TaskItem.isDone to true")

        // 3. Search with Polish diacritics -> open selected search hit.
        vm.openNote(path: "Start.md")
        XCTAssertEqual(vm.activePageId, "Start.md")
        vm.searchQuery = "zażółć"
        vm.runSearch()
        XCTAssertNil(vm.searchError)
        let hit = try XCTUnwrap(vm.searchHits.first(where: { $0.path == "Praca/Zespół/Plan_Łódź.md" }))
        vm.openNote(path: hit.path)
        XCTAssertEqual(vm.activePageId, "Praca/Zespół/Plan_Łódź.md")
        XCTAssertTrue(vm.editorContent.contains("zażółć gęślą jaźń"))

        // 4. Interactive habit toggle updates decoded streak cleanly.
        vm.createHabit(name: "Czytanie", schedule: "daily")
        let habitBefore = try XCTUnwrap(vm.habits.first(where: { $0.name == "Czytanie" }))
        XCTAssertEqual(habitBefore.currentStreak, 0)
        vm.toggleHabit(name: "Czytanie")
        let habitAfter = try XCTUnwrap(vm.habits.first(where: { $0.name == "Czytanie" }))
        XCTAssertEqual(habitAfter.currentStreak, 1)
    }

    @MainActor
    func testTypedDomainModelsHandleMalformedAndEmptyJsonGracefully() {
        let vm = BrulionViewModel(bridge: nil, autoBootstrap: false)
        let malformedInputs = ["{broken", "[not valid", "null", "12345"]

        for bad in malformedInputs {
            vm.applyTreeJson(bad)
            XCTAssertNotNil(vm.vaultTree.decodeError)
            XCTAssertTrue(vm.vaultTree.allPages.isEmpty)

            vm.applyAllPagesJson(bad)
            XCTAssertNotNil(vm.allPagesError)
            XCTAssertTrue(vm.allPages.isEmpty)

            vm.applySearchResultsJson(bad)
            XCTAssertNotNil(vm.searchError)
            XCTAssertTrue(vm.searchHits.isEmpty)

            vm.applyTagsJson(bad)
            XCTAssertNotNil(vm.tagsError)
            XCTAssertTrue(vm.tags.isEmpty)

            vm.applyCalendarJson(bad)
            XCTAssertNotNil(vm.calendarError)
            XCTAssertTrue(vm.calendarItems.isEmpty)

            vm.applyTasksJson(bad)
            XCTAssertNotNil(vm.tasksError)
            XCTAssertTrue(vm.tasks.isEmpty)

            vm.applyFlashcardsJson(bad)
            XCTAssertNotNil(vm.flashcardsError)
            XCTAssertTrue(vm.dueFlashcards.isEmpty)

            vm.applyHabitsJson(bad)
            XCTAssertNotNil(vm.habitsError)
            XCTAssertTrue(vm.habits.isEmpty)

            vm.applyGymJson(bad)
            XCTAssertNotNil(vm.gymError)

            vm.applyCanvasListJson(bad)
            XCTAssertNotNil(vm.canvasError)
            vm.applyCanvasDocumentJson(path: "bad.canvas", rawJson: bad)
            XCTAssertNotNil(vm.activeCanvasError)

            vm.applyBasesListJson(bad)
            XCTAssertNotNil(vm.basesError)
            vm.applyBaseEvaluationJson(path: "bad.base", rawJson: bad)
            XCTAssertNotNil(vm.activeBaseError)

            vm.applyGraphJson(bad)
            XCTAssertNotNil(vm.graphError)

            vm.applyAttachmentsJson(bad)
            XCTAssertNotNil(vm.attachmentsError)

            vm.applyAgentsListJson(bad)
            XCTAssertNotNil(vm.agentsError)

            vm.applyAgentStreamJson(bad)
            XCTAssertNotNil(vm.agentStreamError)

            vm.applyProjectsJson(bad)
            XCTAssertNotNil(vm.projectsError)

            vm.applyExtensionsJson(bad)
            XCTAssertNotNil(vm.extensionsError)

            vm.applyExtensionViewJson(bad)
            XCTAssertNotNil(vm.extensionRenderError)

            vm.applyPdfStatusJson(bad)
            XCTAssertNotNil(vm.pdfError)

            vm.applyWebViewerStatusJson(url: "https://example.com", rawJson: bad)
            XCTAssertNotNil(vm.webViewerError)

            vm.applyBackupsJson(bad)
            XCTAssertNotNil(vm.backupsError)

            vm.applyLogsJson(bad)
            XCTAssertNotNil(vm.logsError)

            vm.applyIoFormatsJson(bad)
            XCTAssertNotNil(vm.ioFormatsError)
        }

        // Empty / whitespace inputs produce clean empty states with zero errors.
        for empty in ["", "   \n  "] {
            vm.applyTreeJson(empty)
            XCTAssertNil(vm.vaultTree.decodeError)
            XCTAssertTrue(vm.vaultTree.allPages.isEmpty)

            vm.applyAllPagesJson(empty)
            XCTAssertNil(vm.allPagesError)
            vm.applyTasksJson(empty)
            XCTAssertNil(vm.tasksError)
            vm.applyLogsJson(empty)
            XCTAssertNil(vm.logsError)
        }

        // Human boundary message helper never leaks raw JSON syntax.
        let extracted = BrulionJsonCodec.humanMessage(
            from: "{\"ok\":false,\"error_code\":\"host_tls_required\",\"error_message\":\"TLS required\"}",
            fallback: "Fallback"
        )
        XCTAssertEqual(extracted, "TLS required (host_tls_required)")
        XCTAssertFalse(extracted.contains("{"))

        let opaque = BrulionJsonCodec.humanMessage(
            from: "{\"raw_only\":true}",
            fallback: "Fallback message"
        )
        XCTAssertEqual(opaque, "Fallback message")
    }

    // MARK: - Wave 1 Parity Tests (Outliner, Editable Bases & Host-Wired PDF)

    func testWave1BlockParserRoundTripsPolishFrontmatterCrlfAndMalformedFences() {
        // Empty and newline-only documents
        let emptyDoc = BrulionBlockParser.parse("")
        XCTAssertTrue(emptyDoc.blocks.isEmpty)
        XCTAssertEqual(BrulionBlockParser.serialize(emptyDoc), "")

        XCTAssertEqual(BrulionBlockParser.serialize(BrulionBlockParser.parse("\n")), "\n")
        XCTAssertEqual(BrulionBlockParser.serialize(BrulionBlockParser.parse("\r\n")), "\r\n")

        // Rich LF document covering frontmatter, H1-H6, bullets, ordered, tasks, quote, callout,
        // code fence, table, math block, horizontal rule, blank lines, and Polish diacritics.
        let richLf = [
            "---",
            "title: Łódź — ąćęłńóśźż",
            "status: aktywny",
            "---",
            "# Nagłówek 1",
            "## Nagłówek 2",
            "### Nagłówek 3",
            "#### Nagłówek 4",
            "##### Nagłówek 5",
            "###### Nagłówek 6",
            "",
            "- Element główny",
            "  - Zagnieżdżony element ąćęłńóśźż",
            "1. Pierwszy krok",
            "2) Drugi krok",
            "- [ ] Otwarte zadanie",
            "- [x] Zamknięte zadanie",
            "* [X] Wielka litera X",
            "> Zwykły cytat",
            "> [!NOTE] Uwaga",
            "> Kontynuacja uwagi",
            "```swift",
            "let x = \"zażółć gęślą jaźń\"",
            "```",
            "~~~bash",
            "echo ok",
            "~~~",
            "| Kolumna | Wartość |",
            "| --- | --- |",
            "| A | 10 |",
            "$$",
            "a^2 + b^2 = c^2",
            "$$",
            "---",
            "Zwykły akapit na końcu.",
        ].joined(separator: "\n") + "\n"

        let parsedLf = BrulionBlockParser.parse(richLf)
        XCTAssertEqual(parsedLf.lineEnding, "\n")
        XCTAssertTrue(parsedLf.endsWithNewline)
        XCTAssertEqual(parsedLf.blocks.first?.kind, .frontmatter)
        XCTAssertEqual(parsedLf.firstEditableBodyIndex, 1)
        XCTAssertEqual(BrulionBlockParser.serialize(parsedLf), richLf)

        let kinds = Set(parsedLf.blocks.map(\.kind))
        for expectedKind in BrulionBlockKind.allCases {
            XCTAssertTrue(kinds.contains(expectedKind), "Missing parsed block kind: \(expectedKind.rawValue)")
        }

        // CRLF round-trip (with and without trailing newline)
        let crlfNoTrail = "---\r\nkey: wartość\r\n---\r\n# Tytuł\r\n- [ ] Zrobić test\r\n```txt\r\nlinia 1\r\nlinia 2\r\n```"
        let parsedCrlf = BrulionBlockParser.parse(crlfNoTrail)
        XCTAssertEqual(parsedCrlf.lineEnding, "\r\n")
        XCTAssertFalse(parsedCrlf.endsWithNewline)
        XCTAssertEqual(BrulionBlockParser.serialize(parsedCrlf), crlfNoTrail)

        let crlfTrail = crlfNoTrail + "\r\n"
        XCTAssertEqual(BrulionBlockParser.serialize(BrulionBlockParser.parse(crlfTrail)), crlfTrail)

        // Unclosed code fence and unclosed math block consume cleanly without crashing or dropping lines.
        let unclosed = "# Start\n```rust\nfn main() {}\nlet z = \"żółć\";"
        let parsedUnclosed = BrulionBlockParser.parse(unclosed)
        XCTAssertEqual(parsedUnclosed.blocks.count, 2)
        XCTAssertEqual(parsedUnclosed.blocks[1].kind, .codeFence)
        XCTAssertEqual(BrulionBlockParser.serialize(parsedUnclosed), unclosed)

        let unclosedMath = "$$\nx + y = z"
        let parsedMath = BrulionBlockParser.parse(unclosedMath)
        XCTAssertEqual(parsedMath.blocks.count, 1)
        XCTAssertEqual(parsedMath.blocks[0].kind, .math)
        XCTAssertEqual(BrulionBlockParser.serialize(parsedMath), unclosedMath)
    }

    func testWave1InlineSpanParserHandlesWikilinksTagsFormattingLinksAndUnsafeSchemes() {
        let line = "See [[Projekty/Łódź|Łódź]] and [[Kraków]] `#not-a-tag` #żółć/test foo#mid #123 &#123; **bold** __strong__ *italic* _em_ snake_case [safe](https://example.com) [evil](javascript:alert(1)) [data](data:text/html,hi) [proto](//evil.example/x) ((blk-1)) ^my-id"
        let spans = BrulionBlockParser.parseInlineSpans(line)

        XCTAssertTrue(spans.contains(where: { $0.kind == .wikilink && $0.target == "Projekty/Łódź" && $0.displayText == "Łódź" }))
        XCTAssertTrue(spans.contains(where: { $0.kind == .wikilink && $0.target == "Kraków" && $0.displayText == "Kraków" }))
        XCTAssertTrue(spans.contains(where: { $0.kind == .code && $0.displayText == "#not-a-tag" }))
        XCTAssertTrue(spans.contains(where: { $0.kind == .tag && $0.target == "żółć/test" }))
        XCTAssertFalse(spans.contains(where: { $0.kind == .tag && $0.target == "mid" }))
        XCTAssertFalse(spans.contains(where: { $0.kind == .tag && $0.target == "123" }))
        XCTAssertTrue(spans.contains(where: { $0.kind == .bold && $0.displayText == "bold" }))
        XCTAssertTrue(spans.contains(where: { $0.kind == .bold && $0.displayText == "strong" }))
        XCTAssertTrue(spans.contains(where: { $0.kind == .italic && $0.displayText == "italic" }))
        XCTAssertTrue(spans.contains(where: { $0.kind == .italic && $0.displayText == "em" }))
        XCTAssertFalse(spans.contains(where: { $0.kind == .italic && $0.displayText == "case" }))
        XCTAssertTrue(spans.contains(where: { $0.kind == .link && $0.target == "https://example.com" && $0.isSafeUrl && $0.isClickable }))
        XCTAssertTrue(spans.contains(where: { $0.kind == .link && $0.target == "javascript:alert(1)" && !$0.isSafeUrl && !$0.isClickable }))
        XCTAssertTrue(spans.contains(where: { $0.kind == .link && $0.target == "data:text/html,hi" && !$0.isSafeUrl && !$0.isClickable }))
        XCTAssertTrue(spans.contains(where: { $0.kind == .link && $0.target == "//evil.example/x" && !$0.isSafeUrl && !$0.isClickable }))
        XCTAssertTrue(spans.contains(where: { $0.kind == .blockRef && $0.target == "blk-1" }))
        XCTAssertTrue(spans.contains(where: { $0.kind == .blockRef && $0.target == "my-id" }))

        // Unclosed syntax falls back cleanly to literal text without dropping characters.
        let unclosed = "Prefix [[broken **bold `code"
        let fallback = BrulionBlockParser.parseInlineSpans(unclosed)
        XCTAssertEqual(fallback.map(\.rawText).joined(), unclosed)
        XCTAssertTrue(fallback.allSatisfy { $0.kind == .text })

        // Direct URL safety assertions
        XCTAssertTrue(BrulionUrlSafety.isSafeLinkUrl("https://brulion.app/docs"))
        XCTAssertTrue(BrulionUrlSafety.isSafeLinkUrl("mailto:test@example.com"))
        XCTAssertTrue(BrulionUrlSafety.isSafeLinkUrl("#heading"))
        XCTAssertFalse(BrulionUrlSafety.isSafeLinkUrl("javascript:void(0)"))
        XCTAssertFalse(BrulionUrlSafety.isSafeLinkUrl("file:///etc/passwd"))
        XCTAssertFalse(BrulionUrlSafety.isSafeLinkUrl("vbscript:msgbox(1)"))
    }

    @MainActor
    func testWave1OutlinerOperationsFoldTaskToggleIndentMoveAnchorLinksAndLockScrub() throws {
        let bridge = try BrulionFFIBridge.openMemory()
        defer { bridge.close() }
        _ = try bridge.rpc(method: "vault.create", paramsJson: "{\"path\":\"/brulion-apple-wave1-outliner\"}")
        let noteBody = "---\ntitle: Główna\n---\n# Sekcja\n- [ ] Kupić żółtą kredę\n- Drugi punkt\nZobacz [[Kraków]] i #żółć\n"
        _ = try bridge.rpc(
            method: "page.create",
            paramsJson: "{\"path\":\"Glowna.md\",\"content\":\"\(BrulionFFIBridge.jsonEscape(noteBody))\"}"
        )
        _ = try bridge.rpc(
            method: "page.create",
            paramsJson: "{\"path\":\"Projekty/Kraków.md\",\"content\":\"# Kraków\\nNotatka docelowa #żółć\\n\"}"
        )

        let vm = BrulionViewModel(bridge: bridge, autoBootstrap: false)
        vm.activePageId = "Glowna.md"
        XCTAssertTrue(vm.reloadActivePageIfClean())
        vm.refreshMetadata()

        // Outliner mode toggle shares single editorContent buffer and lands after frontmatter.
        vm.setOutlinerMode(true)
        XCTAssertTrue(vm.isOutlinerMode)
        XCTAssertEqual(vm.activeBlockIndex, 1)
        XCTAssertEqual(vm.outlineBlocks[0].kind, .frontmatter)

        // Fold/unfold heading hides/shows child blocks.
        let headingId = vm.outlineBlocks[1].id
        let visibleBeforeFold = vm.visibleOutlineBlocks.count
        vm.toggleBlockFold(id: headingId)
        XCTAssertLessThan(vm.visibleOutlineBlocks.count, visibleBeforeFold)
        vm.toggleBlockFold(id: headingId)
        XCTAssertEqual(vm.visibleOutlineBlocks.count, visibleBeforeFold)

        // Frontmatter anchor guards: cannot move down, cannot delete, body cannot move above frontmatter.
        XCTAssertFalse(vm.moveOutlineBlockDown(at: 0))
        XCTAssertFalse(vm.moveOutlineBlockUp(at: 1))
        XCTAssertFalse(vm.deleteOutlineBlock(at: 0))
        XCTAssertEqual(vm.outlineBlocks[0].kind, .frontmatter)

        // Task toggle marks dirty & persists cleanly when persistNow == true.
        XCTAssertTrue(vm.toggleBlockTask(at: 2, persistNow: true))
        XCTAssertFalse(vm.isDirty)
        XCTAssertTrue(vm.editorContent.contains("- [x] Kupić żółtą kredę"))
        let readAfterToggle = try bridge.rpc(method: "page.read", paramsJson: "{\"pageId\":\"Glowna.md\"}")
        XCTAssertTrue(readAfterToggle.contains("- [x] Kupić żółtą kredę"))

        // Indent / outdent / move up / move down
        XCTAssertTrue(vm.indentOutlineBlock(at: 3))
        XCTAssertTrue(vm.editorContent.contains("  - Drugi punkt"))
        XCTAssertTrue(vm.outdentOutlineBlock(at: 3))
        XCTAssertTrue(vm.moveOutlineBlockUp(at: 3))
        XCTAssertEqual(vm.outlineBlocks[2].content, "Drugi punkt")
        XCTAssertTrue(vm.moveOutlineBlockDown(at: 2))
        XCTAssertEqual(vm.outlineBlocks[3].content, "Drugi punkt")

        // Edit / save / insert / delete
        vm.beginEditingBlock(at: 3)
        XCTAssertEqual(vm.editingBlockIndex, 3)
        vm.blockEditDraft = "Zmieniony punkt ąćęłńóśźż"
        XCTAssertTrue(vm.commitBlockEdit())
        XCTAssertTrue(vm.editorContent.contains("Zmieniony punkt ąćęłńóśźż"))
        XCTAssertTrue(vm.insertOutlineBlockAfter(at: 3, kind: .bullet, content: "Nowy wiersz"))
        XCTAssertTrue(vm.editorContent.contains("- Nowy wiersz"))
        XCTAssertTrue(vm.deleteOutlineBlock(at: 4))
        XCTAssertFalse(vm.editorContent.contains("- Nowy wiersz"))

        // Clickable wikilink resolves basename against vault tree; traversal fails closed.
        let unsafeLink = BrulionInlineSpan(id: "u1", kind: .link, rawText: "[x](javascript:alert(1))", displayText: "x", target: "javascript:alert(1)", isSafeUrl: false)
        XCTAssertFalse(vm.activateInlineSpan(unsafeLink))
        XCTAssertNotNil(vm.outlinerStatusError)

        let traversalWiki = BrulionInlineSpan(id: "w0", kind: .wikilink, rawText: "[[../escape]]", displayText: "escape", target: "../escape")
        XCTAssertFalse(vm.activateInlineSpan(traversalWiki))
        XCTAssertEqual(vm.outlinerStatusError, vm.a11y(.outlinerInvalidWikilink))

        let validWiki = BrulionInlineSpan(id: "w1", kind: .wikilink, rawText: "[[Kraków]]", displayText: "Kraków", target: "Kraków")
        XCTAssertTrue(vm.activateInlineSpan(validWiki))
        XCTAssertEqual(vm.activePageId, "Projekty/Kraków.md")

        let tagSpan = BrulionInlineSpan(id: "t1", kind: .tag, rawText: "#żółć", displayText: "#żółć", target: "żółć")
        XCTAssertTrue(vm.activateInlineSpan(tagSpan))
        XCTAssertEqual(vm.selectedDestination, .search)
        XCTAssertEqual(vm.searchQuery, "#żółć")

        // App Lock scrubs outline blocks, edit drafts, and folded state; refuses mutations while locked.
        vm.openNote(path: "Glowna.md")
        vm.beginEditingBlock(at: 2)
        vm.toggleBlockFold(id: vm.outlineBlocks[1].id)
        vm.lockApp()
        XCTAssertTrue(vm.outlineBlocks.isEmpty)
        XCTAssertTrue(vm.visibleOutlineBlocks.isEmpty)
        XCTAssertNil(vm.editingBlockIndex)
        XCTAssertEqual(vm.blockEditDraft, "")
        XCTAssertTrue(vm.collapsedBlockIds.isEmpty)
        XCTAssertFalse(vm.toggleBlockTask(at: 2))
        vm.unlockApp()
    }

    @MainActor
    func testWave1EditableBasesFilterSortAddEditDeleteGuardsAndFailedSavePreservesDirty() throws {
        let bridge = try BrulionFFIBridge.openMemory()
        defer { bridge.close() }
        _ = try bridge.rpc(method: "vault.create", paramsJson: "{\"path\":\"/brulion-apple-wave1-bases\"}")
        _ = try bridge.rpc(
            method: "page.create",
            paramsJson: "{\"path\":\"Zadania/A.md\",\"content\":\"---\\nstatus: todo\\npriority: 10\\n---\\n# A\\n\"}"
        )
        _ = try bridge.rpc(
            method: "page.create",
            paramsJson: "{\"path\":\"Zadania/B.md\",\"content\":\"---\\nstatus: done\\npriority: 2\\n---\\n# B\\n\"}"
        )
        _ = try bridge.rpc(
            method: "page.create",
            paramsJson: "{\"path\":\"Zadania/C.md\",\"content\":\"---\\nstatus: todo\\npriority: 1\\n---\\n# C\\n\"}"
        )
        let baseYaml = "views:\n  - type: table\n    name: Tabela\n    order:\n      - file.name\n      - status\n      - priority\n"
        let saveBaseResp = try bridge.rpc(
            method: "bases.save",
            paramsJson: "{\"path\":\"zadania.base\",\"yaml\":\"\(BrulionFFIBridge.jsonEscape(baseYaml))\"}"
        )
        let initialHash = try extractJsonStringField(saveBaseResp, key: "hash")

        let vm = BrulionViewModel(bridge: bridge, autoBootstrap: false)
        vm.loadDestinationData(.bases)
        vm.selectBase(path: "zadania.base")
        vm.baseSourceYaml = baseYaml
        vm.baseExpectedHash = initialHash
        XCTAssertEqual(vm.baseEditableRows.count, 3)

        // Verify Blood normalizes YAML property names to `note.*` and strips `note.` on save.
        XCTAssertEqual(BrulionBaseYamlHelper.propertyKey(forColumnId: "note.status"), "status")
        XCTAssertEqual(BrulionBaseYamlHelper.propertyKey(forColumnId: "priority"), "priority")
        XCTAssertTrue(BrulionBaseYamlHelper.isReadOnlyColumn(id: "formula.total", isFormula: false))
        XCTAssertTrue(BrulionBaseYamlHelper.isReadOnlyColumn(id: "file", isFormula: false))
        let statusColId = vm.activeBaseResult?.columns.first(where: { $0.id.lowercased().hasSuffix("status") })?.id ?? "note.status"
        let priorityColId = vm.activeBaseResult?.columns.first(where: { $0.id.lowercased().hasSuffix("priority") })?.id ?? "note.priority"

        // Filter (case-insensitive)
        vm.setBaseFilter("DONE")
        XCTAssertEqual(vm.filteredAndSortedBaseRows.map(\.path), ["Zadania/B.md"])
        vm.setBaseFilter("")

        // Numeric-aware sort: asc (1, 2, 10) -> desc (10, 2, 1) -> none
        vm.cycleBaseSort(columnId: priorityColId)
        XCTAssertEqual(vm.baseSortDirection, .asc)
        XCTAssertEqual(vm.filteredAndSortedBaseRows.map(\.path), ["Zadania/C.md", "Zadania/B.md", "Zadania/A.md"])
        vm.cycleBaseSort(columnId: priorityColId)
        XCTAssertEqual(vm.baseSortDirection, .desc)
        XCTAssertEqual(vm.filteredAndSortedBaseRows.map(\.path), ["Zadania/A.md", "Zadania/B.md", "Zadania/C.md"])
        vm.cycleBaseSort(columnId: priorityColId)
        XCTAssertEqual(vm.baseSortDirection, .none)

        // Add row guards: traversal rejected, case-insensitive duplicate rejected, valid Polish path accepted.
        XCTAssertFalse(vm.addBaseRow(path: "../escape.md"))
        XCTAssertNotNil(vm.baseSaveError)
        XCTAssertFalse(vm.addBaseRow(path: "zadania/a.md"))
        XCTAssertEqual(vm.baseSaveError, vm.a11y(.basesDuplicateRowPath))
        XCTAssertTrue(vm.addBaseRow(path: "Zadania/Łódź"))
        XCTAssertTrue(vm.isBaseDirty)
        XCTAssertTrue(vm.baseEditableRows.contains(where: { $0.path == "Zadania/Łódź.md" }))

        // Read-only column guard (`file.*` and formula)
        XCTAssertFalse(vm.updateBaseCell(rowPath: "Zadania/A.md", columnId: "file.name", value: "Hack"))
        XCTAssertFalse(vm.updateBaseCell(rowPath: "Zadania/A.md", columnId: "file.path", value: "Hack"))
        XCTAssertFalse(vm.updateBaseCell(rowPath: "Zadania/A.md", columnId: "formula.total", value: "99"))
        XCTAssertTrue(BrulionBaseYamlHelper.isReadOnlyColumn(id: "calc.total", isFormula: true))

        // Delete row + Discard restores exact pre-edit rows.
        vm.deleteBaseRow(path: "Zadania/C.md")
        vm.discardBaseEdits()
        XCTAssertFalse(vm.isBaseDirty)
        XCTAssertEqual(vm.baseEditableRows.count, 3)

        // Valid cell edit + save persists to Blood backend (writing `status: doing`, NOT `note.status: doing`).
        XCTAssertTrue(vm.updateBaseCell(rowPath: "Zadania/A.md", columnId: statusColId, value: "doing"))
        XCTAssertTrue(vm.isBaseDirty)
        XCTAssertTrue(vm.saveBaseChanges())
        XCTAssertFalse(vm.isBaseDirty)
        XCTAssertNil(vm.baseSaveError)
        let readA = try bridge.rpc(method: "page.read", paramsJson: "{\"pageId\":\"Zadania/A.md\"}")
        XCTAssertTrue(readA.contains("status: doing"), "Expected updated status property in Zadania/A.md, got: \(readA)")
        XCTAssertFalse(readA.contains("note.status:"), "note. prefix must be stripped before writing frontmatter: \(readA)")

        // Failed CAS save (`expectedValue` mismatch from external edit) MUST preserve dirty state & error!
        XCTAssertTrue(vm.updateBaseCell(rowPath: "Zadania/A.md", columnId: statusColId, value: "review"))
        _ = try bridge.rpc(
            method: "page.write",
            paramsJson: "{\"pageId\":\"Zadania/A.md\",\"content\":\"---\\nstatus: external_change\\npriority: 10\\n---\\n# A\\n\"}"
        )
        XCTAssertFalse(vm.saveBaseChanges())
        XCTAssertTrue(vm.isBaseDirty, "Failed bases.saveCells must preserve isBaseDirty == true")
        XCTAssertNotNil(vm.baseSaveError, "Failed bases.saveCells must surface backend error")
        XCTAssertEqual(vm.basePendingCellEdits["Zadania/A.md"]?[statusColId]?.newValue, "review")

        // Stale expectedHash on bases.save also fails closed while preserving dirty state.
        vm.discardBaseEdits()
        XCTAssertTrue(vm.updateBaseCell(rowPath: "Zadania/B.md", columnId: statusColId, value: "archived"))
        vm.baseExpectedHash = "0000000000000000"
        XCTAssertFalse(vm.saveBaseChanges(saveSchemaYaml: true))
        XCTAssertTrue(vm.isBaseDirty, "Failed bases.save CAS must preserve isBaseDirty == true")
        XCTAssertNotNil(vm.baseSaveError)
    }

    @MainActor
    func testWave1PdfHostEffectVaultJailPngValidationHonestErrorsAndLockClear() throws {
        // Real 1x1 PNG (#ff7a66) generated with valid signature, IHDR, IDAT, and IEND CRCs.
        let validPngBase64 = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGP4X5UGAARbAeAdPHK0AAAAAElFTkSuQmCC"
        let fakePdfBase64 = Data("%PDF-1.4\n%%EOF\n".utf8).base64EncodedString()

        // 1. Direct PNG signature validator checks
        XCTAssertNotNil(BrulionPngValidator.decodeAndValidatePng(base64: validPngBase64))
        XCTAssertNil(BrulionPngValidator.decodeAndValidatePng(base64: ""))
        XCTAssertNil(BrulionPngValidator.decodeAndValidatePng(base64: "not-valid-base64!!!"))
        XCTAssertNil(BrulionPngValidator.decodeAndValidatePng(base64: Data("NOT_A_PNG_AT_ALL_01234567890123456789".utf8).base64EncodedString()))
        // Spoofed 8-byte signature with bogus IHDR chunk
        var spoofedBytes = BrulionPngValidator.pngSignature
        spoofedBytes.append(contentsOf: [UInt8](repeating: 0, count: 32))
        XCTAssertNil(BrulionPngValidator.decodeAndValidatePng(base64: Data(spoofedBytes).base64EncodedString()))

        // 2. Unattached router fails closed honestly with localized codec-required message.
        let unattachedVm = BrulionViewModel(bridge: nil, hybridRouter: nil, autoBootstrap: false)
        let unattachedOutcome = unattachedVm.renderPdfPage(path: "Docs/Report.pdf", page: 0, pdfBase64: fakePdfBase64)
        XCTAssertFalse(unattachedOutcome.isSuccess)
        XCTAssertNil(unattachedVm.pdfRenderedPage)
        XCTAssertEqual(unattachedVm.pdfRenderError, unattachedVm.a11y(.pdfErrorCodecRequired))

        // 3. Vault-jail rejects traversal & absolute paths.
        XCTAssertFalse(unattachedVm.renderPdfPage(path: "../secret.pdf", pdfBase64: fakePdfBase64).isSuccess)
        XCTAssertEqual(unattachedVm.pdfRenderError, unattachedVm.a11y(.pdfErrorInvalidPath))
        XCTAssertFalse(unattachedVm.renderPdfPage(path: "/etc/passwd", pdfBase64: fakePdfBase64).isSuccess)
        XCTAssertEqual(unattachedVm.pdfRenderError, unattachedVm.a11y(.pdfErrorInvalidPath))

        // 4. Mocked host_pdf_codec_required executor verifying invocation, valid PNG, spoofed PNG,
        //    unavailable renderer, zoom/page clamping, path-change clear, and App Lock clear.
        var capturedCalls: [(kind: String, payload: String)] = []
        var nextResponse = BrulionRpcResponse(
            status: .ok,
            json: "{\"renderer\":\"pdftoppm\",\"page\":1,\"dpi\":150,\"width\":1,\"height\":1,\"byteLen\":69,\"pngBase64\":\"\(validPngBase64)\"}"
        )

        let vm = BrulionViewModel(
            bridge: nil,
            hybridRouter: nil,
            autoBootstrap: false,
            hostEffectHandler: { kind, payload in
                capturedCalls.append((kind: kind, payload: payload))
                return nextResponse
            }
        )
        vm.pdfPageCount = 2

        let okOutcome = vm.renderPdfPage(path: "Docs/Łódź.pdf", page: 0, pdfBase64: fakePdfBase64)
        XCTAssertTrue(okOutcome.isSuccess)
        XCTAssertEqual(capturedCalls.last?.kind, "host_pdf_codec_required")
        XCTAssertTrue(capturedCalls.last?.payload.contains("\"op\":\"pdf_render_page\"") == true)
        XCTAssertNotNil(vm.pdfRenderedPage)
        XCTAssertEqual(vm.pdfRenderedPage?.width, 1)
        XCTAssertEqual(vm.pdfRenderedPage?.height, 1)
        XCTAssertEqual(vm.pdfRenderedPage?.page, 1)
        XCTAssertNil(vm.pdfRenderError)

        // Page clamping & zoom clamping
        _ = vm.pdfNextPage(path: "Docs/Łódź.pdf", pdfBase64: fakePdfBase64)
        XCTAssertEqual(vm.pdfPageIndex, 1)
        _ = vm.pdfNextPage(path: "Docs/Łódź.pdf", pdfBase64: fakePdfBase64)
        XCTAssertEqual(vm.pdfPageIndex, 1)
        _ = vm.pdfPrevPage(path: "Docs/Łódź.pdf", pdfBase64: fakePdfBase64)
        XCTAssertEqual(vm.pdfPageIndex, 0)
        _ = vm.pdfZoomIn(path: "Docs/Łódź.pdf", pdfBase64: fakePdfBase64)
        XCTAssertEqual(vm.pdfZoomPercent, 125)
        _ = vm.pdfZoomOut(path: "Docs/Łódź.pdf", pdfBase64: fakePdfBase64)
        XCTAssertEqual(vm.pdfZoomPercent, 100)

        // Spoofed non-PNG response must fail closed and clear stale image.
        let spoofedB64 = Data("spoofed-not-png-bytes-at-all-0123456789".utf8).base64EncodedString()
        nextResponse = BrulionRpcResponse(
            status: .ok,
            json: "{\"renderer\":\"pdftoppm\",\"page\":1,\"dpi\":150,\"width\":1,\"height\":1,\"pngBase64\":\"\(spoofedB64)\"}"
        )
        let spoofOutcome = vm.renderPdfPage(path: "Docs/Łódź.pdf", page: 0, pdfBase64: fakePdfBase64)
        XCTAssertFalse(spoofOutcome.isSuccess)
        XCTAssertNil(vm.pdfRenderedPage, "Spoofed non-PNG output must clear stale rendered image")
        XCTAssertEqual(vm.pdfRenderError, vm.a11y(.pdfErrorInvalidPng))

        // Unavailable renderer binary surfaces honest EN/PL/DE error.
        nextResponse = BrulionRpcResponse(
            status: .rpcError,
            json: "{\"ok\":false,\"code\":\"host_pdf_renderer_unavailable\",\"message\":\"pdftoppm missing\"}"
        )
        let unavailOutcome = vm.renderPdfPage(path: "Docs/Łódź.pdf", page: 0, pdfBase64: fakePdfBase64)
        XCTAssertFalse(unavailOutcome.isSuccess)
        XCTAssertNil(vm.pdfRenderedPage)
        XCTAssertEqual(vm.pdfRenderError, vm.a11y(.pdfErrorRendererUnavailable))

        // Re-render valid, then verify path change clears stale image immediately.
        nextResponse = BrulionRpcResponse(
            status: .ok,
            json: "{\"renderer\":\"mutool\",\"page\":1,\"dpi\":150,\"width\":1,\"height\":1,\"pngBase64\":\"\(validPngBase64)\"}"
        )
        XCTAssertTrue(vm.renderPdfPage(path: "Docs/Łódź.pdf", page: 0, pdfBase64: fakePdfBase64).isSuccess)
        XCTAssertNotNil(vm.pdfRenderedPage)
        vm.setPdfDocumentPath("Docs/Other.pdf")
        XCTAssertNil(vm.pdfRenderedPage, "Changing PDF path must clear stale rendered page")

        // Re-render valid, then verify App Lock clears stale image and blocks rendering.
        XCTAssertTrue(vm.renderPdfPage(path: "Docs/Other.pdf", page: 0, pdfBase64: fakePdfBase64).isSuccess)
        XCTAssertNotNil(vm.pdfRenderedPage)
        vm.lockApp()
        XCTAssertNil(vm.pdfRenderedPage, "App Lock must clear rendered PDF preview")
        XCTAssertFalse(vm.renderPdfPage(path: "Docs/Other.pdf", page: 0, pdfBase64: fakePdfBase64).isSuccess)
        XCTAssertEqual(vm.pdfRenderError, vm.a11y(.pdfErrorAppLocked))
    }

    func testWave1TrilingualAccessibilityLabelsAndPolishDiacritics() {
        let wave1Keys: [BrulionA11yString] = [
            .editorModeSource, .editorModeOutliner, .editorModeToggle,
            .outlinerEmptyNote, .outlinerFoldBlock, .outlinerUnfoldBlock,
            .outlinerToggleTask, .outlinerIndentBlock, .outlinerOutdentBlock,
            .outlinerMoveUp, .outlinerMoveDown, .outlinerEditBlock,
            .outlinerSaveBlock, .outlinerCancelEdit, .outlinerInsertBlock,
            .outlinerDeleteBlock, .outlinerBlockEditor, .outlinerFrontmatterLocked,
            .outlinerUnsafeUrlBlocked, .outlinerInvalidWikilink, .outlinerLockedRedacted,
            .basesFilterField, .basesSortAsc, .basesSortDesc, .basesSortNone,
            .basesNewRowField, .basesAddRowButton, .basesDeleteRowButton,
            .basesSaveButton, .basesDiscardButton, .basesUnsavedBadge,
            .basesReadOnlyBadge, .basesCellLabel, .basesInvalidRowPath,
            .basesDuplicateRowPath, .basesSaveFailed,
            .pdfZoomOutButton, .pdfZoomInButton, .pdfZoomLabel, .pdfRenderedPreview,
            .pdfErrorCodecRequired, .pdfErrorRendererUnavailable, .pdfErrorInvalidPng,
            .pdfErrorInvalidPath, .pdfErrorNotFound, .pdfErrorInvalidPdf,
            .pdfErrorAppLocked, .pdfRenderedOk,
        ]
        var polishCombined = ""
        for locale in BrulionLocale.allCases {
            for key in wave1Keys {
                let text = key.localized(for: locale)
                XCTAssertFalse(text.isEmpty, "Empty text for \(key.rawValue) (\(locale.rawValue))")
                XCTAssertNotEqual(text, key.rawValue, "Raw key leak for \(key.rawValue) (\(locale.rawValue))")
                XCTAssertFalse(text.contains("{"), "Unresolved placeholder in \(key.rawValue) (\(locale.rawValue))")
                if locale == .pl {
                    polishCombined.append(text.lowercased())
                }
            }
        }
        for diacritic in ["ą", "ć", "ę", "ł", "ń", "ó", "ś", "ź", "ż"] {
            XCTAssertTrue(
                polishCombined.contains(diacritic),
                "Wave 1 Polish strings missing diacritic '\(diacritic)'"
            )
        }
    }

    // MARK: - JSON test helpers

    private func extractJsonStringField(_ json: String, key: String) throws -> String {
        guard let data = json.data(using: .utf8),
              let obj = try JSONSerialization.jsonObject(with: data) as? [String: Any],
              let value = obj[key] as? String
        else {
            XCTFail("Missing string field '\(key)' in JSON: \(json)")
            throw BrulionBridgeError.rpcError(rawJson: json)
        }
        return value
    }

    private func extractFirstArrayObjectStringField(_ json: String, key: String) throws -> String {
        guard let data = json.data(using: .utf8),
              let arr = try JSONSerialization.jsonObject(with: data) as? [[String: Any]],
              let first = arr.first,
              let value = first[key] as? String
        else {
            XCTFail("Missing array[0].'\(key)' string field in JSON: \(json)")
            throw BrulionBridgeError.rpcError(rawJson: json)
        }
        return value
    }

    private func parseJsonObject(_ json: String) throws -> [String: Any] {
        guard let data = json.data(using: .utf8),
              let obj = try JSONSerialization.jsonObject(with: data) as? [String: Any]
        else {
            XCTFail("Expected JSON object, got: \(json)")
            throw BrulionBridgeError.rpcError(rawJson: json)
        }
        return obj
    }
}
