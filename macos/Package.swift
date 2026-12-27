// swift-tools-version: 6.2
import PackageDescription

// The app without Xcode: `./build.sh` makes Ravenglass.app of it.
let package = Package(
    name: "Ravenglass",
    platforms: [.macOS(.v26)],
    targets: [
        // Both made by core/build-apple.sh.
        .binaryTarget(name: "RavenglassRustFFI", path: "Frameworks/RavenglassRustFFI.xcframework"),
        .target(name: "RavenglassRust", dependencies: ["RavenglassRustFFI"], swiftSettings: [.swiftLanguageMode(.v5)], linkerSettings: [.linkedFramework("CoreServices")]),
        // Copied by sync-islands.sh.
        .target(name: "Islands"),
        .executableTarget(name: "Ravenglass", dependencies: ["Islands", "RavenglassRust"], swiftSettings: [.swiftLanguageMode(.v5)]),
        .testTarget(name: "RavenglassTests", dependencies: ["Ravenglass"], swiftSettings: [.swiftLanguageMode(.v5)]),
    ]
)
