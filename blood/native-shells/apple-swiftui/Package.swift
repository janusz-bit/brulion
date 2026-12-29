// swift-tools-version: 5.10
import Foundation
import PackageDescription

let xcframeworkPath = ProcessInfo.processInfo.environment["BRULION_XCFRAMEWORK_PATH"]?
    .trimmingCharacters(in: .whitespacesAndNewlines)

let cBrulionFFITarget: Target = {
    if let path = xcframeworkPath, !path.isEmpty {
        return .binaryTarget(
            name: "CBrulionFFI",
            path: path
        )
    }
    return .target(
        name: "CBrulionFFI",
        path: "Sources/CBrulionFFI",
        publicHeadersPath: ".",
        linkerSettings: [
            .linkedLibrary("brulion_blood"),
        ]
    )
}()

let package = Package(
    name: "BrulionAppleShell",
    platforms: [
        .macOS(.v14),
        .iOS(.v17),
    ],
    products: [
        .executable(name: "BrulionApp", targets: ["BrulionApp"]),
    ],
    targets: [
        cBrulionFFITarget,
        .executableTarget(
            name: "BrulionApp",
            dependencies: ["CBrulionFFI"],
            path: "Sources/BrulionApp"
        ),
        .testTarget(
            name: "BrulionAppTests",
            dependencies: ["BrulionApp"],
            path: "Tests/BrulionAppTests"
        ),
    ]
)
