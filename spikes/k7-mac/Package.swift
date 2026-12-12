// swift-tools-version:5.9
// SPDX-License-Identifier: GPL-3.0-or-later
// K7 spike: a native SwiftUI window over the k7_serve process. Throwaway.
import PackageDescription

let package = Package(
    name: "K7",
    platforms: [.macOS(.v14)],
    targets: [.executableTarget(name: "K7", path: "Sources/K7")]
)
