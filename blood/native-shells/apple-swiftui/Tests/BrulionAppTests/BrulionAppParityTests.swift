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
