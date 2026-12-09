// swift-tools-version:5.10
import PackageDescription

// scripts/build-macos.sh writes the universal Rust static library here, the header into
// Sources/SokkiFFI, and the Swift bindings into Sources/SokkiKit/Generated.
let rustLibDir = Context.packageDirectory + "/../build/rust"

let package = Package(
    name: "Sokki",
    platforms: [.macOS(.v13)],
    targets: [
        .systemLibrary(name: "SokkiFFI"),
        .target(
            name: "SokkiKit",
            dependencies: ["SokkiFFI"],
            linkerSettings: [.linkedLibrary("iconv"), .unsafeFlags(["-L", rustLibDir])]
        ),
        .executableTarget(name: "Sokki", dependencies: ["SokkiKit"]),
        .testTarget(name: "SokkiKitTests", dependencies: ["SokkiKit"]),
    ]
)
