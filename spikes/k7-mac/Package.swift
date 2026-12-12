// swift-tools-version:6.0
// SPDX-License-Identifier: GPL-3.0-or-later
// K7 spike: a native SwiftUI window over the k7_serve process. Throwaway.
// K7B: the same over a copy of the Tauri Edit view layout (two k7_serve processes).
import PackageDescription

let package = Package(
    name: "K7",
    platforms: [.macOS(.v15)],  // v15 for ScrollPosition (the K7B sweep scroll)
    targets: [
        .executableTarget(name: "K7", path: "Sources/K7"),
        .executableTarget(name: "K7B", path: "Sources/K7B"),
    ],
    swiftLanguageModes: [.v5]  // tools 6.0 only for .macOS(.v15); keep the Swift 5 checks the spike was written for
)
