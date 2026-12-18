// swift-tools-version: 6.0
// SPDX-License-Identifier: GPL-3.0-or-later
// The native macOS shell (S14 §2.12). Tools 6.0, Swift 6 language mode, macOS 15 or later.
import PackageDescription

let package = Package(
    name: "Rawflow",
    platforms: [.macOS(.v15)],
    products: [.executable(name: "Rawflow", targets: ["Rawflow"])],
    targets: [
        // Generated only (S14 §2.10 item 4): `mac/tools/gen.sh` writes both files.
        .target(name: "RawflowProtocol"),
        // One C function: the frame ring's acquire load of `gen` (S14 §2.5 item 9, §6).
        .target(name: "RawflowAtomic"),
        .target(name: "RawflowKit", dependencies: ["RawflowProtocol", "RawflowAtomic"]),
        .executableTarget(name: "Rawflow", dependencies: ["RawflowKit", "RawflowProtocol"]),
        .testTarget(name: "RawflowKitTests", dependencies: ["Rawflow", "RawflowKit", "RawflowProtocol"]),
    ],
    swiftLanguageModes: [.v6]
)
