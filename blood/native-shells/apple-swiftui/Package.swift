// swift-tools-version: 5.10
import PackageDescription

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
        .target(
            name: "CBrulionFFI",
            path: "Sources/CBrulionFFI",
            publicHeadersPath: ".",
            linkerSettings: [
                .linkedLibrary("brulion_blood"),
            ]
        ),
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
